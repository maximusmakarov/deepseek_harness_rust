#!/usr/bin/env python3
"""Browser e2e for the dshr Web UI (ROADMAP 6.4/6.8).

Drives headless Chrome over the DevTools protocol, with no npm dependency:
the same harness `scripts/plugin-smoke.py` uses for the client-half bridge.
The server replays a cassette, so the scenario is deterministic:

  chat message -> approval dialog (bash) -> Allow -> tool execution ->
  streamed answer -> the file really exists in the workspace.

Chrome is required; the script skips with exit code 0 when it is missing.

Usage:
    python3 scripts/web-e2e.py [--binary target/debug/dshr] [--keep]
"""

from __future__ import annotations

import argparse
import base64
import importlib.util
import json
import os
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import threading
import shutil
import subprocess
import sys
import tempfile
import time
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TOKEN = "web-e2e-token"
# A cold CI runner compiles the 700 KB wasm bundle and paints the first frame
# well after 20 s; the local deadline must not decide whether CI is green.
LOAD_TIMEOUT = 90.0
STEP_TIMEOUT = 60.0
PROMPT = "write the artifact file and report back"
SECOND_PROMPT = "fix the notes file"

CASSETTE = {
    "model": "deepseek-flash",
    "calls": [
        [
            {"type": "start", "model": "deepseek-flash"},
            {"type": "tool_use_start", "index": 0, "id": "call_1", "name": "bash"},
            {"type": "tool_input_delta", "index": 0, "json": json.dumps({"command": "echo e2e > artifact.txt"})},
            {"type": "done", "stop_reason": "tool_use"},
        ],
        [
            {"type": "start", "model": "deepseek-flash"},
            {"type": "text_delta", "text": "Wrote the artifact."},
            {"type": "done", "stop_reason": "end_turn"},
        ],
        [
            {"type": "start", "model": "deepseek-flash"},
            {"type": "tool_use_start", "index": 0, "id": "call_2", "name": "edit"},
            {"type": "tool_input_delta", "index": 0, "json": json.dumps({
                "path": "notes.txt", "old_string": "old line", "new_string": "new line"})},
            {"type": "done", "stop_reason": "tool_use"},
        ],
        [
            {"type": "start", "model": "deepseek-flash"},
            {"type": "text_delta", "text": "Edited the notes."},
            {"type": "done", "stop_reason": "end_turn"},
        ],
        [
            {"type": "start", "model": "deepseek-flash"},
            {"type": "tool_use_start", "index": 0, "id": "call_3", "name": "bash"},
            {"type": "tool_input_delta", "index": 0, "json": json.dumps({
                "command": "sleep 0.2; echo queued"})},
            {"type": "done", "stop_reason": "tool_use"},
        ],
        [
            {"type": "start", "model": "deepseek-flash"},
            {"type": "text_delta", "text": "Ran the queued command."},
            {"type": "done", "stop_reason": "end_turn"},
        ],
        [
            {"type": "start", "model": "deepseek-flash"},
            {"type": "tool_use_start", "index": 0, "id": "call_4", "name": "todo"},
            {"type": "tool_input_delta", "index": 0, "json": json.dumps({
                "items": [
                    {"content": "queue the follow-up", "status": "in_progress"},
                    {"content": "drain after done", "status": "pending"},
                ]})},
            {"type": "done", "stop_reason": "tool_use"},
        ],
        [
            {"type": "start", "model": "deepseek-flash"},
            {"type": "text_delta", "text": "Planned the queue."},
            {"type": "done", "stop_reason": "end_turn"},
        ],
        [
            {"type": "start", "model": "deepseek-flash"},
            {"type": "tool_use_start", "index": 0, "id": "call_5", "name": "bash"},
            {"type": "tool_input_delta", "index": 0, "json": json.dumps({
                "command": "echo auto-reviewed"})},
            {"type": "done", "stop_reason": "tool_use"},
        ],
        [
            {"type": "start", "model": "deepseek-flash"},
            {"type": "text_delta", "text": json.dumps({
                "decision": "allow",
                "reason": "echo stays inside the workspace"})},
            {"type": "done", "stop_reason": "end_turn"},
        ],
        [
            {"type": "start", "model": "deepseek-flash"},
            {"type": "text_delta", "text": "Auto review passed."},
            {"type": "done", "stop_reason": "end_turn"},
        ],
    ],
}


def load_smoke():
    """Reuse the stdlib CDP client from plugin-smoke.py."""
    spec = importlib.util.spec_from_file_location("plugin_smoke", ROOT / "scripts" / "plugin-smoke.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)  # type: ignore[union-attr]
    return module



def nested_sandbox_unavailable() -> bool:
    """macOS agent sandboxes cannot apply a second seatbelt profile.

    CI and a normal terminal run the bash-tool write; a nested agent sandbox
    reports ``sandbox_apply: Operation not permitted`` and the persistent shell
    never starts, so the file assertion below would be a false red.
    """
    if sys.platform != "darwin":
        return False
    try:
        result = subprocess.run(
            ["/usr/bin/sandbox-exec", "-p", "(version 1)(allow default)", "/usr/bin/true"],
            capture_output=True,
            timeout=10,
        )
    except (OSError, subprocess.SubprocessError):
        return False
    return result.returncode != 0

def start_model_endpoint() -> tuple[ThreadingHTTPServer, str]:
    """A tiny OpenAI-compatible listing the discovery button can ask."""

    class Handler(BaseHTTPRequestHandler):
        def do_GET(self) -> None:  # noqa: N802 - http.server API
            if not self.path.endswith("/models"):
                self.send_response(404)
                self.send_header("content-length", "0")
                self.end_headers()
                return
            body = json.dumps(
                {
                    "data": [
                        {"id": "acme-one", "name": "Acme One"},
                        {"id": "acme-two", "name": "Acme Two"},
                    ]
                }
            ).encode()
            self.send_response(200)
            self.send_header("content-type", "application/json")
            self.send_header("content-length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def log_message(self, *_args: object) -> None:
            pass

    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server, f"http://127.0.0.1:{server.server_address[1]}/v1"


def start_serve(binary: Path, home: Path, workspace: Path, port: int, cassette: Path) -> subprocess.Popen:
    process = subprocess.Popen(
        [
            str(binary),
            "--home",
            str(home),
            "serve",
            "--port",
            str(port),
            "--token",
            TOKEN,
            "--cassette",
            str(cassette),
            "--profile",
            "default",
            "--model",
            "deepseek-flash",
            # Nested sandboxes (a CI container or an agent sandbox) cannot run
            # macOS seatbelt; local verification may opt into danger-full-access.
            *(["--danger"] if os.environ.get("DSHR_E2E_DANGER") == "1" else []),
        ],
        cwd=workspace,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
    )
    deadline = time.time() + 60
    while time.time() < deadline:
        if process.poll() is not None:
            output = process.stdout.read() if process.stdout else ""
            raise RuntimeError(f"server exited early:\n{output}")
        try:
            with urllib.request.urlopen(f"http://127.0.0.1:{port}/v1/health", timeout=1):
                return process
        except OSError:
            time.sleep(0.2)
    raise RuntimeError("server did not become healthy")


def evaluate(smoke, dt, expression: str, attempts: int = 8):
    """Evaluate in the page, retrying while a navigation swaps contexts."""
    last = None
    for _ in range(attempts):
        try:
            return dt.eval(expression)
        except Exception as error:  # noqa: BLE001 - retried below
            last = error
            time.sleep(0.25)
    raise TimeoutError(f"evaluate failed: {last}")


def choose_menu_option(
    smoke, dt, selector: str, label: str, prelude: str = ""
) -> None:
    """Click the chip-menu option whose text matches.

    The composer menus (mode preset, access level) are rebuilt on every open, so
    opening the chip, any typing that must precede it and the option click have
    to run in one page script — `prelude` is that leading code. The call sites
    below used to inline the whole block with small variations.
    """
    evaluate(
        smoke,
        dt,
        f"""(() => {{
            {prelude}
            const option = [...document.querySelectorAll('{selector}')]
                .find((button) => (button.textContent || '').includes('{label}'));
            if (!option) throw new Error('menu option not found: ' + '{label}');
            option.click();
            return true;
        }})()""",
    )


def capture_screenshot(dt, directory: str | None, name: str) -> None:
    """Write one PNG for manual visual review (no pixel gate)."""
    if not directory:
        return
    folder = Path(directory)
    folder.mkdir(parents=True, exist_ok=True)
    data = dt.call("Page.captureScreenshot", {"format": "png"})["data"]
    (folder / f"{name}.png").write_bytes(base64.b64decode(data))


def require_live() -> bool:
    return os.environ.get("DSHR_REQUIRE_LIVE") == "1"


def run(args: argparse.Namespace) -> int:
    smoke = load_smoke()
    chrome = smoke.chrome_binary()
    if not chrome:
        if require_live():
            print("FAIL: chrome was not found and DSHR_REQUIRE_LIVE=1")
            return 1
        print("SKIP: chrome was not found (set CHROME)")
        return 0
    # Resolve before spawning: the child runs with `cwd=workspace`, so a
    # relative `--binary target/debug/dshr` would be resolved inside that temp
    # directory and fail with ENOENT (this broke CI once).
    binary = Path(args.binary).resolve()
    if not binary.is_file():
        if require_live():
            print(f"FAIL: binary not built and DSHR_REQUIRE_LIVE=1: {binary}")
            return 1
        print(f"SKIP: binary not built: {binary}")
        return 0

    home = Path(tempfile.mkdtemp(prefix="dshr-web-home-"))
    workspace = Path(tempfile.mkdtemp(prefix="dshr-web-work-"))
    (workspace / "notes.txt").write_text("old line\n")
    profile = Path(tempfile.mkdtemp(prefix="dshr-web-chrome-"))
    cassette = home / "cassette.json"
    cassette.write_text(json.dumps(CASSETTE))

    serve_port = smoke.free_port()
    chrome_port = smoke.free_port()
    while chrome_port == serve_port:
        chrome_port = smoke.free_port()
    ru_home = Path(tempfile.mkdtemp(prefix="dshr-web-ru-home-"))
    smoke_server = smoke_chrome = ru_server = None
    model_server = None
    models_url = ""
    failures: list[str] = []
    checks = 0

    def send_prompt(text: str) -> None:
        # Wait for the send button: it is disabled while a turn is running.
        smoke.wait_until(
            lambda: evaluate(smoke, dt, "!document.querySelector('button[type=submit]')?.disabled"),
            timeout=STEP_TIMEOUT,
            label="composer idle",
        )
        evaluate(
            smoke,
            dt,
            """(() => {
                const ta = document.querySelector('textarea');
                const setter = Object.getOwnPropertyDescriptor(
                    window.HTMLTextAreaElement.prototype, 'value').set;
                setter.call(ta, %s);
                ta.dispatchEvent(new Event('input', {bubbles: true}));
                document.querySelector('button[type=submit]').click();
                return true;
            })()""" % json.dumps(text),
        )

    def check(label: str, condition: bool, detail: object = "") -> None:
        nonlocal checks
        checks += 1
        if condition:
            print(f"PASS {label}")
        else:
            print(f"FAIL {label} {detail}")
            failures.append(label)

    try:
        # One npm-installed Cordis plugin so the Installed tab has a real
        # manifest version; the entry is a no-op sidecar plugin.
        # The profile is pinned below (`--profile default`), so the install
        # directory is packages/demo regardless of the host's DSH_PROFILE.
        plugin_store = home / "cordis" / "packages" / "demo"
        (plugin_store / "node_modules" / "demo-plugin").mkdir(parents=True)
        (plugin_store / "package.json").write_text(json.dumps({
            "name": "demo",
            "private": True,
            "dependencies": {"demo-plugin": "^1.0.0"},
        }))
        (plugin_store / "node_modules" / "demo-plugin" / "package.json").write_text(
            json.dumps({"name": "demo-plugin", "version": "1.4.2"})
        )
        (workspace / "demo-plugin").mkdir()
        # The same demo plugin exposes a settings namespace (C5.6c) so the
        # generated page has a real schema to render and save.
        (workspace / "demo-plugin" / "index.js").write_text(
            "export const Config = Object.assign(\n"
            "  (value = {}) => ({ level: 'info', retries: 2, ...value }),\n"
            "  {\n"
            "    type: 'object',\n"
            "    toJSON: () => ({\n"
            "      type: 'object',\n"
            "      properties: {\n"
            "        level: { type: 'string', meta: { description: 'Log level' } },\n"
            "        retries: { type: 'number' },\n"
            "      },\n"
            "    }),\n"
            "  },\n"
            ");\n"
            "export function apply() {}\n"
        )
        # The harness asserts English labels across the shell and the Models
        # tab, so the smoke home pins the UI language instead of inheriting the
        # product default (`ru`).
        (home / "config.yaml").write_text(
            "version: 1\n"
            "model:\n"
            "  provider: deepseek-account\n"
            "  name: deepseek-flash\n"
            "ui:\n"
            "  language: en\n"
            "plugins:\n"
            "  cordis:\n"
            "    - name: demo\n"
            "      entry: demo-plugin/index.js\n"
            "      enabled: true\n"
        )
        smoke_server = start_serve(binary, home, workspace, serve_port, cassette)
        model_server, models_url = start_model_endpoint()
        smoke_chrome = smoke.start_chrome_with_retry(chrome, chrome_port, profile)
        dt = smoke.DevTools(smoke.page_target(chrome_port))
        dt.call("Page.enable")
        dt.call("Runtime.enable")
        dt.call(
            "Emulation.setDeviceMetricsOverride",
            {"width": 1440, "height": 900, "deviceScaleFactor": 1, "mobile": False},
        )
        url = f"http://127.0.0.1:{serve_port}/?token={TOKEN}"
        dt.call("Page.navigate", {"url": url})

        def composer_ready() -> bool:
            return bool(evaluate(smoke, dt, "!!document.querySelector('textarea')"))

        try:
            smoke.wait_until(composer_ready, timeout=LOAD_TIMEOUT, label="web ui loaded")
        except Exception:  # noqa: BLE001 - one reload absorbs a cold start
            print("retrying the page load once")
            dt.call("Page.reload", {"ignoreCache": True})
            smoke.wait_until(composer_ready, timeout=LOAD_TIMEOUT, label="web ui loaded")
        check("web ui renders the chat composer", True)
        check(
            "chat output has left and right resize handles",
            evaluate(smoke, dt, "document.querySelectorAll('.chat-resize').length") == 2,
        )
        evaluate(
            smoke,
            dt,
            """(() => {
                const shell = document.querySelector('.app-shell');
                const handle = document.querySelector('.chat-resize-right');
                const x = 900;
                handle.dispatchEvent(new PointerEvent('pointerdown', {bubbles:true, cancelable:true, clientX:x, pointerId:1}));
                shell.dispatchEvent(new PointerEvent('pointermove', {bubbles:true, cancelable:true, clientX:x+80, pointerId:1}));
                shell.dispatchEvent(new PointerEvent('pointerup', {bubbles:true, cancelable:true, clientX:x+80, pointerId:1}));
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: "1080px"
            in evaluate(
                smoke,
                dt,
                "getComputedStyle(document.querySelector('.app-shell')).getPropertyValue('--dshr-chat-width')",
            ),
            timeout=STEP_TIMEOUT,
            label="chat width changed",
        )
        check("dragging the handle widens the output", True)
        evaluate(
            smoke,
            dt,
            "document.querySelector('.chat-resize-right').dispatchEvent(new MouseEvent('dblclick', {bubbles:true}))",
        )
        smoke.wait_until(
            lambda: "920px"
            in evaluate(
                smoke,
                dt,
                "getComputedStyle(document.querySelector('.app-shell')).getPropertyValue('--dshr-chat-width')",
            ),
            timeout=STEP_TIMEOUT,
            label="chat width reset",
        )
        check("double-click resets the output width", True)

        capture_screenshot(dt, args.screenshots, "01-empty")
        check(
            "empty conversation shows the hero",
            evaluate(smoke, dt, "!!document.querySelector('.empty-hero')") is True,
        )

        # Plugins → Installed shows the manifest version of the seeded plugin;
        # the registry check is on demand (no network in this test).
        evaluate(
            smoke,
            dt,
            """(() => {
                const button = [...document.querySelectorAll('.sidebar-actions button')]
                    .find(b => b.textContent.trim() === 'Plugins');
                if (!button) return false;
                button.click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(smoke, dt, "!!document.querySelector('dialog.plugins-dialog')"),
            timeout=STEP_TIMEOUT,
            label="plugins dialog",
        )
        evaluate(
            smoke,
            dt,
            """(() => {
                const tab = [...document.querySelectorAll('.plugins-tabs button')]
                    .find(b => b.textContent.trim() === 'Installed');
                if (!tab) return false;
                tab.click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(smoke, dt, "!!document.querySelector('.plugin-installed')"),
            timeout=STEP_TIMEOUT,
            label="installed plugins",
        )
        installed_card = evaluate(
            smoke,
            dt,
            "document.querySelector('.plugin-installed[data-plugin=\\\"demo\\\"]')?.innerText || ''",
        )
        installed_version = evaluate(
            smoke,
            dt,
            "document.querySelector('.plugin-installed[data-plugin=\\\"demo\\\"] .plugin-version')?.dataset.version || ''",
        )
        check(
            "installed plugin shows its package and manifest version",
            "demo-plugin v1.4.2" in installed_card and installed_version == "1.4.2",
            installed_card,
        )
        check(
            "the installed tab offers an on-demand update check",
            evaluate(
                smoke,
                dt,
                "!!document.querySelector('.plugin-check-updates')",
            )
            is True,
        )
        evaluate(smoke, dt, "document.querySelector('.plugins-close')?.click()")
        smoke.wait_until(
            lambda: evaluate(smoke, dt, "!document.querySelector('dialog.plugins-dialog')"),
            timeout=STEP_TIMEOUT,
            label="plugins dialog closed",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "document.querySelectorAll('.composer-model option').length > 0",
            ),
            timeout=STEP_TIMEOUT,
            label="model picker options",
        )
        check("composer exposes the model picker", True)
        evaluate(
            smoke,
            dt,
            """(() => {
                const input = document.querySelector(".attach-button input[type=file]");
                const png = atob("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAusB9Y9Z1ioAAAAASUVORK5CYII=");
                const bytes = Uint8Array.from(png, c => c.charCodeAt(0));
                const file = new File([bytes], "pixel.png", {type: "image/png"});
                const transfer = new DataTransfer();
                transfer.items.add(file);
                input.files = transfer.files;
                input.dispatchEvent(new Event("change", {bubbles: true}));
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(smoke, dt, "!!document.querySelector('.attachment-thumb img')"),
            timeout=STEP_TIMEOUT,
            label="image attachment preview",
        )
        check("composer previews an image attachment", True)
        evaluate(smoke, dt, "document.querySelector('.attachment-thumb button').click()")
        check(
            "attachment can be removed before sending",
            evaluate(smoke, dt, "!document.querySelector('.attachment-thumb')") is True,
        )
        evaluate(
            smoke,
            dt,
            """(() => {
                const input = document.querySelector(".attach-button input[type=file]");
                const file = new File(["hello attachment"], "notes.txt", {type: "text/plain"});
                const transfer = new DataTransfer();
                transfer.items.add(file);
                input.files = transfer.files;
                input.dispatchEvent(new Event("change", {bubbles: true}));
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(smoke, dt, "!!document.querySelector('.attachment-thumb.file')"),
            timeout=STEP_TIMEOUT,
            label="text attachment chip",
        )
        chip = evaluate(
            smoke,
            dt,
            "document.querySelector('.attachment-thumb.file')?.innerText || ''",
        )
        check(
            "a text file is attached as a chip, not an image preview",
            "notes.txt" in chip and evaluate(smoke, dt, "!document.querySelector('.attachment-thumb img')") is True,
            chip,
        )
        evaluate(smoke, dt, "document.querySelector('.attachment-thumb.file button')?.click()")
        check(
            "the text attachment can be removed too",
            evaluate(smoke, dt, "!document.querySelector('.attachment-thumb.file')") is True,
        )
        evaluate(
            smoke,
            dt,
            """(() => {
                const input = document.querySelector(".attach-button input[type=file]");
                const file = new File(["MZ"], "setup.exe", {type: "application/x-msdownload"});
                const transfer = new DataTransfer();
                transfer.items.add(file);
                input.files = transfer.files;
                input.dispatchEvent(new Event("change", {bubbles: true}));
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(smoke, dt, "!!document.querySelector('.attachment-note')"),
            timeout=STEP_TIMEOUT,
            label="unsupported attachment note",
        )
        note = evaluate(smoke, dt, "document.querySelector('.attachment-note')?.innerText || ''")
        check(
            "an unsupported file is refused with a visible reason",
            "setup.exe" in note and "unsupported" in note.lower(),
            note,
        )
        evaluate(
            smoke,
            dt,
            """(() => {
                const textarea = document.querySelector('textarea');
                const png = atob("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAusB9Y9Z1ioAAAAASUVORK5CYII=");
                const bytes = Uint8Array.from(png, c => c.charCodeAt(0));
                const file = new File([bytes], "pasted.png", {type: "image/png"});
                const transfer = new DataTransfer();
                transfer.items.add(file);
                textarea.focus();
                const event = new ClipboardEvent("paste", {
                    clipboardData: transfer,
                    bubbles: true,
                    cancelable: true,
                });
                textarea.dispatchEvent(event);
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(smoke, dt, "!!document.querySelector('.attachment-thumb img')"),
            timeout=STEP_TIMEOUT,
            label="pasted image attachment",
        )
        check("a pasted image becomes an attachment", True)
        evaluate(smoke, dt, "document.querySelector('.attachment-thumb button')?.click()")
        evaluate(
            smoke,
            dt,
            """(() => {
                const area = document.querySelector('form textarea');
                const setter = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set;
                setter.call(area, '/');
                area.dispatchEvent(new Event('input', {bubbles: true}));
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(smoke, dt, "!!document.querySelector('.preset-menu')"),
            timeout=STEP_TIMEOUT,
            label="slash mode menu",
        )
        check(
            "slash menu lists the four modes",
            evaluate(smoke, dt, "document.querySelectorAll('.preset-option').length") == 4,
        )
        check(
            "slash menu names each role",
            evaluate(smoke, dt, "document.querySelectorAll('.preset-role').length") == 4,
        )
        choose_menu_option(smoke, dt, '.preset-option', 'Plan')
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "document.querySelector('.preset-chip')?.textContent.includes('Plan')",
            ),
            timeout=STEP_TIMEOUT,
            label="Plan mode chip",
        )
        check("selecting Plan updates the mode chip", True)
        choose_menu_option(
            smoke, dt, '.preset-option', 'Coding', prelude="document.querySelector('.preset-chip').click();"
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "document.querySelector('.preset-chip')?.textContent.includes('Coding')",
            ),
            timeout=STEP_TIMEOUT,
            label="Coding mode chip",
        )
        check("mode chip returns to Coding", True)
        choose_menu_option(
            smoke,
            dt,
            '.preset-option',
            'Plan',
            prelude=(
                "const area = document.querySelector('form textarea');"
                "const setter = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set;"
                "setter.call(area, 'keep this draft');"
                "area.dispatchEvent(new Event('input', {bubbles: true}));"
                "document.querySelector('.preset-chip').click();"
            ),
        )
        check(
            "changing mode from the chip keeps the draft",
            evaluate(smoke, dt, "document.querySelector('form textarea').value") == "keep this draft",
        )
        choose_menu_option(
            smoke,
            dt,
            '.preset-option',
            'Coding',
            prelude=(
                "const area = document.querySelector('form textarea');"
                "const setter = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set;"
                "setter.call(area, '');"
                "area.dispatchEvent(new Event('input', {bubbles: true}));"
                "document.querySelector('.preset-chip').click();"
            ),
        )
        evaluate(smoke, dt, "document.querySelector('.access-chip').click()")
        smoke.wait_until(
            lambda: evaluate(smoke, dt, "!!document.querySelector('.access-menu')"),
            timeout=STEP_TIMEOUT,
            label="access level menu",
        )
        check(
            "access menu lists four levels",
            evaluate(smoke, dt, "document.querySelectorAll('.access-option').length") == 4,
        )
        check(
            "full access is offered on a workspace server",
            evaluate(
                smoke,
                dt,
                "[...document.querySelectorAll('.access-option')].find(b => b.textContent.includes('Full access')).disabled",
            )
            is False,
        )
        choose_menu_option(smoke, dt, '.access-option', 'Full access')
        smoke.wait_until(
            lambda: evaluate(smoke, dt, "!!document.querySelector('.confirm-dialog')"),
            timeout=STEP_TIMEOUT,
            label="full access risk gate",
        )
        check(
            "full access gate starts unchecked and disabled",
            evaluate(
                smoke,
                dt,
                """(() => {
                    const dialog = document.querySelector('.confirm-dialog');
                    const check = dialog.querySelector('input[type=checkbox]');
                    const confirm = dialog.querySelector('button.primary');
                    return !check.checked && confirm.disabled;
                })()""",
            )
            is True,
        )
        evaluate(
            smoke,
            dt,
            "document.querySelector('.confirm-check input').click()",
        )
        check(
            "acknowledging the risk enables full access",
            evaluate(
                smoke,
                dt,
                "!document.querySelector('.confirm-dialog button.primary').disabled",
            )
            is True,
        )
        evaluate(
            smoke,
            dt,
            "document.querySelector('.confirm-dialog button.primary').click()",
        )
        check(
            "full access chip is applied after confirmation",
            evaluate(
                smoke,
                dt,
                "document.querySelector('.access-chip')?.textContent.includes('Full access')",
            )
            is True,
        )
        evaluate(smoke, dt, "document.querySelector('.access-chip').click()")
        choose_menu_option(smoke, dt, '.access-option', 'Workspace write')
        evaluate(smoke, dt, "document.querySelector('.access-chip').click()")
        smoke.wait_until(
            lambda: evaluate(smoke, dt, "!!document.querySelector('.access-menu')"),
            timeout=STEP_TIMEOUT,
            label="access menu reopened",
        )
        check(
            "auto review is available and marked experimental",
            evaluate(
                smoke,
                dt,
                """(() => {
                    const option = [...document.querySelectorAll('.access-option')]
                        .find(b => b.textContent.includes('Auto review'));
                    return !!option && !option.disabled && option.textContent.includes('EXP');
                })()""",
            )
            is True,
        )
        choose_menu_option(smoke, dt, '.access-option', 'Read only')
        check(
            "access chip switches to Read only",
            evaluate(
                smoke,
                dt,
                "document.querySelector('.access-chip')?.textContent.includes('Read only')",
            )
            is True,
        )
        evaluate(smoke, dt, "document.querySelector('.access-chip').click()")
        choose_menu_option(smoke, dt, '.access-option', 'Workspace write')
        check(
            "official DSH tokens are loaded",
            evaluate(
                smoke,
                dt,
                "getComputedStyle(document.body).getPropertyValue('--dsw-alias-bg-base').trim() !== ''",
            )
            is True,
        )

        clicked_new = evaluate(
            smoke,
            dt,
            """(() => {
                const button = [...document.querySelectorAll('button')]
                    .find(b => b.textContent.trim() === 'New session');
                if (!button) return false;
                button.click();
                return true;
            })()""",
        )
        check("New session button starts a session", clicked_new is True)
        smoke.wait_until(
            lambda: evaluate(smoke, dt, "!!document.querySelector('button.session')"),
            timeout=STEP_TIMEOUT,
            label="session listed in the sidebar",
        )
        check(
            "sessions are grouped by day",
            evaluate(smoke, dt, "!!document.querySelector('.session-group')") is True,
        )

        # Phase 2: the sidebar collapses to the 56px rail and reopens without
        # losing the session list.
        evaluate(
            smoke,
            dt,
            "document.querySelector('.sidebar-toggle').click()",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "document.querySelector('.app-shell')?.classList.contains('sidebar-collapsed')",
            ),
            timeout=STEP_TIMEOUT,
            label="sidebar collapsed",
        )
        check(
            "sidebar collapses to the 56px rail",
            evaluate(
                smoke,
                dt,
                "Math.round(document.querySelector('.app-sidebar').getBoundingClientRect().width)",
            )
            == 56,
        )
        evaluate(
            smoke,
            dt,
            "document.querySelector('.sidebar-toggle').click()",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "!document.querySelector('.app-shell')?.classList.contains('sidebar-collapsed')",
            ),
            timeout=STEP_TIMEOUT,
            label="sidebar reopened",
        )
        check(
            "sidebar reopens at 280px",
            evaluate(
                smoke,
                dt,
                "Math.round(document.querySelector('.app-sidebar').getBoundingClientRect().width)",
            )
            == 280,
        )
        # Drag the sidebar resizer: the width follows the pointer and is
        # clamped to the reference 264..420 range.
        evaluate(
            smoke,
            dt,
            """(() => {
                const handle = document.querySelector('.sidebar-resize');
                const shell = document.querySelector('.app-shell');
                handle.dispatchEvent(new PointerEvent('pointerdown', {bubbles: true, clientX: 280}));
                shell.dispatchEvent(new PointerEvent('pointermove', {bubbles: true, clientX: 360}));
                shell.dispatchEvent(new PointerEvent('pointerup', {bubbles: true, clientX: 360}));
                return true;
            })()""",
        )
        check(
            "sidebar resizer grows the column",
            evaluate(
                smoke,
                dt,
                "Math.round(document.querySelector('.app-sidebar').getBoundingClientRect().width)",
            )
            == 360,
        )
        evaluate(
            smoke,
            dt,
            """(() => {
                const handle = document.querySelector('.sidebar-resize');
                const shell = document.querySelector('.app-shell');
                handle.dispatchEvent(new PointerEvent('pointerdown', {bubbles: true, clientX: 360}));
                shell.dispatchEvent(new PointerEvent('pointermove', {bubbles: true, clientX: 280}));
                shell.dispatchEvent(new PointerEvent('pointerup', {bubbles: true, clientX: 280}));
                return true;
            })()""",
        )
        check(
            "sidebar resizer restores the default width",
            evaluate(
                smoke,
                dt,
                "Math.round(document.querySelector('.app-sidebar').getBoundingClientRect().width)",
            )
            == 280,
        )

        # Send the prompt through the real form path (native setter + input event
        # so the Leptos signal sees the change).
        send_prompt(PROMPT)

        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "[...document.querySelectorAll('dialog h3')].some(h => h.textContent.includes('Approval'))",
            ),
            timeout=STEP_TIMEOUT,
            label="approval dialog",
        )
        check("approval dialog is shown for bash", True)
        approval_text = evaluate(smoke, dt, "document.querySelector('dialog')?.textContent || ''")
        check("approval names the tool", "bash" in approval_text, approval_text)

        clicked = evaluate(
            smoke,
            dt,
            """(() => {
                const button = [...document.querySelectorAll('dialog button')]
                    .find(b => b.textContent.trim() === 'Allow');
                if (!button) return false;
                button.click();
                return true;
            })()""",
        )
        check("Allow button resolves the approval", clicked is True)

        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "document.querySelector('#messages')?.textContent.includes('Wrote the artifact.')",
            ),
            timeout=STEP_TIMEOUT,
            label="streamed answer",
        )
        check("streamed answer is rendered", True)
        check(
            "context meter appears after a turn",
            evaluate(smoke, dt, "!!document.querySelector('.context-meter')") is True,
        )
        check(
            "turn tail exposes the turn navigator",
            evaluate(
                smoke,
                dt,
                "!!document.querySelector('.turn-tail .turn-jump')",
            )
            is True,
        )
        capture_screenshot(dt, args.screenshots, "02-chat")
        check(
            "assistant answers render through markdown",
            evaluate(
                smoke,
                dt,
                "!!document.querySelector('.assistant-text .markdown p')",
            )
            is True,
        )
        evaluate(
            smoke,
            dt,
            """(() => {
                Object.defineProperty(navigator, 'clipboard', {
                    configurable: true,
                    value: {writeText: () => Promise.resolve()},
                });
                return true;
            })()""",
        )
        evaluate(smoke, dt, "document.querySelector('.message-copy')?.click()")
        smoke.wait_until(
            lambda: evaluate(smoke, dt, "document.querySelector('#status')?.innerText === 'copied'"),
            timeout=STEP_TIMEOUT,
            label="copied message",
        )
        check("a chat row copies its text", True)

        # Command palette: Cmd+K opens, Enter runs the filtered command, Escape
        # closes it again.
        evaluate(
            smoke,
            dt,
            """document.dispatchEvent(new KeyboardEvent('keydown', {
                key: 'k', metaKey: true, bubbles: true, cancelable: true,
            }))""",
        )
        smoke.wait_until(
            lambda: evaluate(smoke, dt, "!!document.querySelector('.command-palette')"),
            timeout=STEP_TIMEOUT,
            label="command palette",
        )
        check("Cmd+K opens the command palette", True)
        evaluate(
            smoke,
            dt,
            """(() => {
                const input = document.querySelector('.palette-input');
                const setter = Object.getOwnPropertyDescriptor(
                    window.HTMLInputElement.prototype, 'value').set;
                setter.call(input, 'settings');
                input.dispatchEvent(new Event('input', {bubbles: true}));
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "[...document.querySelectorAll('.palette-item')].some(el => el.textContent.includes('Settings'))",
            ),
            timeout=STEP_TIMEOUT,
            label="filtered palette",
        )
        evaluate(
            smoke,
            dt,
            """document.querySelector('.palette-input').dispatchEvent(
                new KeyboardEvent('keydown', {key: 'Enter', bubbles: true, cancelable: true})
            )""",
        )
        smoke.wait_until(
            lambda: evaluate(smoke, dt, "!!document.querySelector('.settings-nav')"),
            timeout=STEP_TIMEOUT,
            label="settings from palette",
        )
        check("the palette runs the selected command", True)
        evaluate(smoke, dt, "document.querySelector('.settings-close')?.click()")
        smoke.wait_until(
            lambda: evaluate(smoke, dt, "!document.querySelector('.settings-nav')"),
            timeout=STEP_TIMEOUT,
            label="settings closed",
        )
        evaluate(
            smoke,
            dt,
            """document.dispatchEvent(new KeyboardEvent('keydown', {
                key: 'k', metaKey: true, bubbles: true, cancelable: true,
            }))""",
        )
        smoke.wait_until(
            lambda: evaluate(smoke, dt, "!!document.querySelector('.palette-input')"),
            timeout=STEP_TIMEOUT,
            label="command palette reopened",
        )
        evaluate(
            smoke,
            dt,
            """document.querySelector('.palette-input').dispatchEvent(
                new KeyboardEvent('keydown', {key: 'Escape', bubbles: true, cancelable: true})
            )""",
        )
        smoke.wait_until(
            lambda: evaluate(smoke, dt, "!document.querySelector('.command-palette')"),
            timeout=STEP_TIMEOUT,
            label="command palette closed",
        )
        check("Escape closes the command palette", True)

        # Chat/turn model: the shell tags each message with its turn ordinal and
        # keeps the composer/message slot regions mounted for chain entries.
        turns = evaluate(
            smoke,
            dt,
            """(() => [...document.querySelectorAll('#messages .message')]
                .map(node => node.dataset.turn ?? null))()""",
        )
        check(
            "messages carry the shell turn ordinal",
            isinstance(turns, list)
            and len(turns) >= 2
            and turns[0] is not None
            and turns[0] == turns[1],
            turns,
        )
        regions = evaluate(
            smoke,
            dt,
            """(() => ({
                composer: !!document.querySelector('[data-region="composer.actions"]'),
                messageAction: !!document.querySelector('[data-region="message.action"]'),
            }))()""",
        )
        check(
            "shell mounts composer and message action regions",
            isinstance(regions, dict) and regions.get("composer") is True and regions.get("messageAction") is True,
            regions,
        )

        messages = evaluate(smoke, dt, "document.querySelector('#messages')?.textContent || ''")
        check("tool card is rendered for bash", "bash" in messages, messages)

        # Rename a session from the sidebar (in-app dialog).
        evaluate(smoke, dt, "document.querySelector('.session-rename')?.click()")
        smoke.wait_until(
            lambda: evaluate(smoke, dt, "!!document.querySelector('.confirm-dialog input.input')"),
            timeout=STEP_TIMEOUT,
            label="rename dialog",
        )
        evaluate(
            smoke,
            dt,
            """(() => {
                const input = document.querySelector('.confirm-dialog input.input');
                const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
                setter.call(input, 'Renamed by e2e');
                input.dispatchEvent(new Event('input', {bubbles: true}));
                document.querySelector('.confirm-dialog button.primary').click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "[...document.querySelectorAll('.session-title')].some(el => el.textContent.trim() === 'Renamed by e2e')",
            ),
            timeout=STEP_TIMEOUT,
            label="renamed session",
        )
        renamed = json.loads(
            urllib.request.urlopen(
                urllib.request.Request(
                    f"http://127.0.0.1:{serve_port}/v1/sessions",
                    headers={"Authorization": f"Bearer {TOKEN}"},
                )
            ).read()
        )["sessions"]
        check(
            "a renamed session is persisted",
            any(session.get("title") == "Renamed by e2e" for session in renamed),
            renamed,
        )
        evaluate(smoke, dt, "window.prompt = () => null")

        # Sidebar search filters the loaded sessions client-side.
        evaluate(
            smoke,
            dt,
            """(() => {
                const input = document.querySelector('.sidebar-search input');
                const setter = Object.getOwnPropertyDescriptor(
                    window.HTMLInputElement.prototype, 'value').set;
                setter.call(input, 'zzz-no-such-session');
                input.dispatchEvent(new Event('input', {bubbles: true}));
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(smoke, dt, "!!document.querySelector('.sidebar-empty')"),
            timeout=STEP_TIMEOUT,
            label="empty session search",
        )
        check(
            "session search hides non-matching sessions",
            evaluate(smoke, dt, "document.querySelectorAll('.session').length === 0") is True,
        )
        evaluate(smoke, dt, "document.querySelector('.sidebar-search-clear')?.click()")
        smoke.wait_until(
            lambda: evaluate(smoke, dt, "document.querySelectorAll('.session').length > 0"),
            timeout=STEP_TIMEOUT,
            label="session search cleared",
        )
        check("clearing the search restores the sessions", True)

        # Models settings: provider rows, the editor, a saved profile and a
        # provider added from the catalog, all persisted in models.yaml.
        evaluate(
            smoke,
            dt,
            """(() => {
                const button = [...document.querySelectorAll('header button')]
                    .find(b => b.textContent.trim() === 'Settings');
                if (!button) return false;
                button.click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "!!document.querySelector('dialog h3') && document.querySelector('dialog h3').textContent.trim() === 'Settings'",
            ),
            timeout=STEP_TIMEOUT,
            label="settings dialog",
        )
        capture_screenshot(dt, args.screenshots, "03-settings")

        # Generated plugin settings (C5.6c): the demo plugin's `Config` is a
        # namespace, so the Built-in plugins tab renders its schema fields and
        # saves through the revision-fenced endpoint.
        evaluate(
            smoke,
            dt,
            """(() => {
                const tab = [...document.querySelectorAll('.settings-nav button')]
                    .find(b => b.textContent.trim() === 'Built-in plugins');
                if (!tab) return false;
                tab.click();
                return true;
            })()""",
        )

        def plugin_settings_card() -> bool:
            # The sidecar may still be connecting when the page mounts; each
            # poll asks the section to reload until the namespace shows up.
            evaluate(
                smoke,
                dt,
                """(() => {
                    const panel = document.querySelector('[data-testid="plugin-settings"]');
                    if (!panel) return false;
                    if (!panel.querySelector('[data-namespace="demo-plugin"]')) {
                        panel.querySelector('[data-testid="plugin-settings-refresh"]').click();
                    }
                    return true;
                })()""",
            )
            return evaluate(
                smoke,
                dt,
                """!!document.querySelector(
                    '[data-namespace="demo-plugin"] .plugin-settings-field',
                )""",
            )

        smoke.wait_until(
            plugin_settings_card,
            timeout=STEP_TIMEOUT,
            label="plugin settings page",
        )
        check(
            "plugin settings renders schema fields",
            evaluate(
                smoke,
                dt,
                """(() => {
                    const card = document.querySelector('[data-namespace="demo-plugin"]');
                    return !!card && !!card.querySelector('[data-field="level"] input');
                })()""",
            )
            is True,
        )
        evaluate(
            smoke,
            dt,
            """(() => {
                const input = document.querySelector(
                    '[data-namespace="demo-plugin"] [data-field="level"] input',
                );
                if (!input) return false;
                const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
                setter.call(input, 'debug');
                input.dispatchEvent(new Event('input', { bubbles: true }));
                return true;
            })()""",
        )
        evaluate(
            smoke,
            dt,
            """(() => {
                const button = document.querySelector('[data-namespace="demo-plugin"] button.primary');
                if (!button) return false;
                button.click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                """document.querySelector(
                    '[data-namespace="demo-plugin"] [data-testid="plugin-settings-status"]',
                )?.textContent.trim() === 'Saved'""",
            ),
            timeout=STEP_TIMEOUT,
            label="plugin settings saved",
        )
        settings_file = home / "cordis" / "settings.json"
        stored = settings_file.read_text() if settings_file.exists() else "missing"
        check(
            "plugin settings are persisted",
            settings_file.exists() and '"level": "debug"' in stored,
            stored,
        )

        # Account shows the local identity from the health handshake, and
        # General writes ui.language through the user layer (live for Models).
        # Identity fields (home/workspace) are only served to an authenticated
        # caller now, so the Account check reads health with the token.
        health = json.loads(
            urllib.request.urlopen(
                urllib.request.Request(
                    f"http://127.0.0.1:{serve_port}/v1/health",
                    headers={"Authorization": f"Bearer {TOKEN}"},
                )
            ).read()
        )
        evaluate(
            smoke,
            dt,
            """(() => {
                const tab = [...document.querySelectorAll('.settings-nav button')]
                    .find(b => b.textContent.trim() === 'Account');
                if (!tab) return false;
                tab.click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(smoke, dt, "!!document.querySelector('.account-grid')"),
            timeout=STEP_TIMEOUT,
            label="account section",
        )
        account_text = evaluate(
            smoke, dt, "document.querySelector('.account-grid')?.innerText || ''"
        )
        check(
            "account shows the local home, workspace and version",
            health.get("home") in account_text
            and health.get("workspace") in account_text
            and health.get("version") in account_text,
            account_text,
        )

        evaluate(
            smoke,
            dt,
            """(() => {
                const tab = [...document.querySelectorAll('.settings-nav button')]
                    .find(b => b.textContent.trim() === 'General');
                if (!tab) return false;
                tab.click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(smoke, dt, "!!document.querySelector('#settings-language')"),
            timeout=STEP_TIMEOUT,
            label="general section",
        )
        initial_language = evaluate(
            smoke, dt, "document.querySelector('#settings-language')?.value || ''"
        )
        check("general reads the configured language", initial_language == "en", initial_language)
        check(
            "desktop update status stays hidden without the desktop shell",
            evaluate(smoke, dt, "!document.querySelector('[data-desktop-update]')") is True,
        )

        def config_has(fragment: str) -> bool:
            try:
                return fragment in (home / "config.yaml").read_text()
            except OSError:
                return False

        def queue_file_contains(fragment: str) -> bool:
            try:
                files = list((home / "sessions").glob("*/queue.json"))
                return any(fragment in path.read_text() for path in files)
            except OSError:
                return False

        def queue_file_is_empty() -> bool:
            try:
                files = list((home / "sessions").glob("*/queue.json"))
                return bool(files) and all(path.read_text().strip() == "[]" for path in files)
            except OSError:
                return False

        evaluate(
            smoke,
            dt,
            """(() => {
                const select = document.querySelector('#settings-language');
                select.value = 'ru';
                select.dispatchEvent(new Event('change', {bubbles: true}));
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: config_has("language: ru"),
            timeout=STEP_TIMEOUT,
            label="language ru written",
        )
        evaluate(
            smoke,
            dt,
            """(() => {
                const tab = [...document.querySelectorAll('.settings-nav button')]
                    .find(b => b.textContent.trim() === 'Models');
                tab.click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "(() => { const section = document.querySelector('.models-section'); return !!section && /[\\u0400-\\u04FF]/.test(section.innerText); })()",
            ),
            timeout=STEP_TIMEOUT,
            label="models switched to russian",
        )
        check("language applies live to the Models tab", True)

        evaluate(
            smoke,
            dt,
            """(() => {
                const tab = [...document.querySelectorAll('.settings-nav button')]
                    .find(b => b.textContent.trim() === 'General');
                tab.click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(smoke, dt, "!!document.querySelector('#settings-language')"),
            timeout=STEP_TIMEOUT,
            label="general reopened",
        )
        evaluate(
            smoke,
            dt,
            """(() => {
                const select = document.querySelector('#settings-language');
                select.value = 'en';
                select.dispatchEvent(new Event('change', {bubbles: true}));
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: config_has("language: en"),
            timeout=STEP_TIMEOUT,
            label="language en written",
        )
        check("language switches back without a reload", True)

        # Enter-to-send: General owns the toggle; off makes Enter a newline and
        # keeps Cmd/Ctrl+Enter as the shortcut.
        evaluate(
            smoke,
            dt,
            "document.querySelector('[data-setting=enter-to-send]')?.click()",
        )
        smoke.wait_until(
            lambda: config_has("enter_to_send: false"),
            timeout=STEP_TIMEOUT,
            label="enter-to-send disabled",
        )
        evaluate(smoke, dt, "document.querySelector('.settings-close')?.click()")
        smoke.wait_until(
            lambda: evaluate(smoke, dt, "!document.querySelector('dialog.settings-dialog')"),
            timeout=STEP_TIMEOUT,
            label="settings closed for enter test",
        )
        evaluate(
            smoke,
            dt,
            """(() => {
                const ta = document.querySelector('textarea');
                const setter = Object.getOwnPropertyDescriptor(
                    window.HTMLTextAreaElement.prototype, 'value').set;
                setter.call(ta, 'enter keeps newline');
                ta.dispatchEvent(new Event('input', {bubbles: true}));
                ta.focus();
                return document.activeElement === ta;
            })()""",
        )
        dt.call("Input.dispatchKeyEvent", {
            "type": "keyDown",
            "key": "Enter",
            "code": "Enter",
            "windowsVirtualKeyCode": 13,
            "nativeVirtualKeyCode": 13,
        })
        dt.call("Input.dispatchKeyEvent", {
            "type": "keyUp",
            "key": "Enter",
            "code": "Enter",
            "windowsVirtualKeyCode": 13,
            "nativeVirtualKeyCode": 13,
        })
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "document.querySelector('textarea')?.value.includes('enter keeps newline')",
            ),
            timeout=STEP_TIMEOUT,
            label="enter left the draft",
        )
        check(
            "with the toggle off, Enter does not send",
            evaluate(
                smoke,
                dt,
                "!document.querySelector('#messages')?.textContent.includes('enter keeps newline')",
            )
            is True,
        )
        evaluate(
            smoke,
            dt,
            """(() => {
                const ta = document.querySelector('textarea');
                const setter = Object.getOwnPropertyDescriptor(
                    window.HTMLTextAreaElement.prototype, 'value').set;
                setter.call(ta, '');
                ta.dispatchEvent(new Event('input', {bubbles: true}));
                return true;
            })()""",
        )
        # Reopen General and restore the default before the preset flow.
        evaluate(
            smoke,
            dt,
            """(() => {
                const button = [...document.querySelectorAll('header button')]
                    .find(b => b.textContent.trim() === 'Settings');
                button.click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(smoke, dt, "!!document.querySelector('dialog.settings-dialog')"),
            timeout=STEP_TIMEOUT,
            label="settings reopened for enter test",
        )
        evaluate(
            smoke,
            dt,
            """(() => {
                const tab = [...document.querySelectorAll('.settings-nav button')]
                    .find(b => b.textContent.trim() === 'General');
                tab.click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(smoke, dt, "!!document.querySelector('[data-setting=enter-to-send]')"),
            timeout=STEP_TIMEOUT,
            label="general settings for enter test",
        )
        evaluate(
            smoke,
            dt,
            "document.querySelector('[data-setting=enter-to-send]')?.click()",
        )
        smoke.wait_until(
            lambda: config_has("enter_to_send: true"),
            timeout=STEP_TIMEOUT,
            label="enter-to-send restored",
        )
        check("the enter toggle round-trips through config.yaml", True)

        # Agent presets: four roles, one server-side default for new sessions.
        evaluate(
            smoke,
            dt,
            """(() => {
                const tab = [...document.querySelectorAll('.settings-nav button')]
                    .find(b => b.textContent.trim() === 'Agent presets');
                if (!tab) return false;
                tab.click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke, dt, "document.querySelectorAll('.preset-card').length === 4"
            ),
            timeout=STEP_TIMEOUT,
            label="agent presets section",
        )
        presets_text = evaluate(
            smoke, dt, "document.querySelector('.preset-grid')?.innerText || ''"
        )
        check(
            "agent presets list all four roles",
            all(
                role in presets_text
                for role in ("Plan", "Coding", "Question", "Orchestration")
            ),
            presets_text,
        )
        default_badge = evaluate(
            smoke,
            dt,
            "document.querySelector('.preset-card.active')?.dataset.preset || ''",
        )
        check("agent presets mark the configured default", default_badge == "coding", default_badge)
        evaluate(
            smoke,
            dt,
            """(() => {
                const card = document.querySelector('.preset-card[data-preset="plan"]');
                const button = [...card.querySelectorAll('button')]
                    .find(b => b.textContent.trim() === 'Make default');
                if (!button) return false;
                button.click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: config_has("default_preset: plan"),
            timeout=STEP_TIMEOUT,
            label="default preset written",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "document.querySelector('.preset-card.active')?.dataset.preset === 'plan'",
            ),
            timeout=STEP_TIMEOUT,
            label="default preset badge",
        )
        check("changing the default moves the badge", True)

        # A reload starts with no session, so the health handshake applies the
        # persisted default to the composer chip.
        dt.call("Page.reload")
        smoke.wait_until(
            lambda: evaluate(smoke, dt, "!!document.querySelector('textarea')"),
            timeout=LOAD_TIMEOUT,
            label="web ui reloaded for the preset default",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "document.querySelector('.preset-chip')?.textContent.includes('Plan')",
            ),
            timeout=STEP_TIMEOUT,
            label="default preset on the composer",
        )
        check("the new-session default reaches the composer", True)
        # Settings closed on reload; reopen so the Models flow below continues.
        evaluate(
            smoke,
            dt,
            """(() => {
                const button = [...document.querySelectorAll('header button')]
                    .find(b => b.textContent.trim() === 'Settings');
                if (!button) return false;
                button.click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke, dt, "!!document.querySelector('dialog.settings-dialog')"
            ),
            timeout=STEP_TIMEOUT,
            label="settings reopened after reload",
        )
        # The reload cleared the open session; restore it so the later turns
        # keep writing to the same journal.
        evaluate(
            smoke,
            dt,
            "document.querySelector('.session-row .session')?.click()",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke, dt, "document.querySelectorAll('.chat-node.message').length >= 2"
            ),
            timeout=STEP_TIMEOUT,
            label="session restored after reload",
        )

        evaluate(
            smoke,
            dt,
            """(() => {
                const tab = [...document.querySelectorAll('.settings-nav button')]
                    .find(b => b.textContent.trim() === 'Models');
                if (!tab) return false;
                tab.click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "!!document.querySelector('.models-section')",
            ),
            timeout=STEP_TIMEOUT,
            label="models section",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "!!document.querySelector('.models-row[data-provider=\"deepseek-account\"]')",
            ),
            timeout=STEP_TIMEOUT,
            label="catalog provider row",
        )
        smoke.wait_until(
            lambda: evaluate(smoke, dt, "!!document.querySelector('.onboarding-modal')"),
            timeout=STEP_TIMEOUT,
            label="welcome notice",
        )
        evaluate(
            smoke,
            dt,
            """(() => {
                [...document.querySelectorAll('.onboarding-modal button')]
                    .find(b => b.textContent.trim() === 'Continue').click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "!!document.querySelector('.onboarding-modal input[autocomplete=\"new-password\"]')",
            ),
            timeout=STEP_TIMEOUT,
            label="credential step",
        )
        evaluate(
            smoke,
            dt,
            """(() => {
                const input = document.querySelector('.onboarding-modal input');
                const setter = Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, 'value').set;
                setter.call(input, 'sk-e2e-onboarding-123456');
                input.dispatchEvent(new Event('input', {bubbles: true}));
                return true;
            })()""",
        )
        # The button starts disabled for an empty field; Leptos updates the
        # attribute after the signal settles, so wait before clicking it.
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                """(() => {
                    const button = [...document.querySelectorAll('.onboarding-modal button')]
                        .find(b => b.textContent.trim() === 'Save key');
                    return !!button && !button.disabled;
                })()""",
            ),
            timeout=STEP_TIMEOUT,
            label="save key enabled",
        )
        evaluate(
            smoke,
            dt,
            """(() => {
                [...document.querySelectorAll('.onboarding-modal button')]
                    .find(b => b.textContent.trim() === 'Save key').click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(smoke, dt, "!document.querySelector('.onboarding-modal')"),
            timeout=STEP_TIMEOUT,
            label="onboarding finished",
        )
        check(
            "the first-run notice is acknowledged durably",
            "welcome_version: 1" in (home / "models.yaml").read_text()
            if (home / "models.yaml").exists()
            else False,
        )
        credentials_file = home / "credentials.json"
        credentials = credentials_file.read_text() if credentials_file.exists() else ""
        check(
            "onboarding stores the key write-only",
            "sk-e2e-onboarding-123456" in credentials,
            "missing" if not credentials_file.exists() else "value absent",
        )
        check(
            "the credentials file is private",
            credentials_file.exists()
            and (credentials_file.stat().st_mode & 0o777) == 0o600,
            oct(credentials_file.stat().st_mode & 0o777) if credentials_file.exists() else "missing",
        )
        check(
            "models mounts its child slot regions",
            bool(
                evaluate(
                    smoke,
                    dt,
                    """!!document.querySelector('[data-region="settings.models.card"]')
                        && !!document.querySelector('[data-region="settings.models.footer"]')
                        && !!document.querySelector('[data-region="settings.models.sign-in"]')""",
                )
            ),
        )
        check(
            "models lists the active provider with its catalog models",
            evaluate(
                smoke,
                dt,
                """(() => {
                    const row = document.querySelector('.models-row[data-provider="deepseek-account"]');
                    return row ? row.textContent : '';
                })()""",
            ).find("2 model(s)") >= 0,
            evaluate(smoke, dt, "document.querySelector('.models-section')?.textContent || ''"),
        )

        def open_add_card():
            smoke.wait_until(
                lambda: evaluate(
                    smoke,
                    dt,
                    """(() => {
                        const add = [...document.querySelectorAll('.models-add button')]
                            .find(b => b.textContent.trim() === 'Add model provider' && !b.disabled);
                        if (!add) return false;
                        add.click();
                        return true;
                    })()""",
                ),
                timeout=STEP_TIMEOUT,
                label="add provider button",
            )
            smoke.wait_until(
                lambda: evaluate(smoke, dt, "!!document.querySelector('.models-add-card')"),
                timeout=STEP_TIMEOUT,
                label="add provider card",
            )
            smoke.wait_until(
                lambda: evaluate(smoke, dt, "!!document.querySelector('.models-add-card select')"),
                timeout=STEP_TIMEOUT,
                label="catalog add panel",
            )

        # The account row is read-only; edit a catalog provider instead:
        # endpoint override and a renamed model.
        open_add_card()
        evaluate(
            smoke,
            dt,
            """(() => {
                const select = document.querySelector('.models-add-card select');
                select.value = 'deepseek-official';
                select.dispatchEvent(new Event('change', {bubbles: true}));
                return true;
            })()""",
        )
        # The panel mounts once and switching modes keeps the catalog choice.
        evaluate(
            smoke,
            dt,
            """(() => {
                [...document.querySelectorAll('.models-add-card .models-mode button')]
                    .find(b => b.textContent.trim() === 'Custom model API').click();
                [...document.querySelectorAll('.models-add-card .models-mode button')]
                    .find(b => b.textContent.trim() === 'Catalog provider').click();
                return true;
            })()""",
        )
        check(
            "add card keeps the catalog draft across modes",
            evaluate(
                smoke,
                dt,
                "document.querySelector('.models-add-card select')?.value || ''",
            )
            == "deepseek-official",
            "catalog selection survived the mode switch",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                """[...document.querySelectorAll('.models-add-card button')]
                    .some(b => b.textContent.trim() === 'Add' && !b.disabled)""",
            ),
            timeout=STEP_TIMEOUT,
            label="add button enabled",
        )
        evaluate(
            smoke,
            dt,
            """(() => {
                [...document.querySelectorAll('.models-add-card button')]
                    .find(b => b.textContent.trim() === 'Add').click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                """!!document.querySelector('.models-editor-card[data-provider="deepseek-official"]')""",
            ),
            timeout=STEP_TIMEOUT,
            label="provider editor",
        )
        evaluate(
            smoke,
            dt,
            """(() => {
                const editor = document.querySelector('.models-editor-card[data-provider="deepseek-official"]');
                editor.querySelector('.models-model-block .models-expand').click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "!!document.querySelector('.models-editor-card[data-provider=\"deepseek-official\"] .model-name')",
            ),
            timeout=STEP_TIMEOUT,
            label="model options expanded",
        )
        evaluate(
            smoke,
            dt,
            """(() => {
                const editor = document.querySelector('.models-editor-card[data-provider="deepseek-official"]');
                const fields = editor.querySelectorAll('.models-field input');
                const setter = Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, 'value').set;
                setter.call(fields[0], 'https://gateway.example/anthropic');
                fields[0].dispatchEvent(new Event('input', {bubbles: true}));
                const nameInput = editor.querySelector('.models-model-options .model-name');
                setter.call(nameInput, 'E2E Flash');
                nameInput.dispatchEvent(new Event('input', {bubbles: true}));
                const save = [...editor.querySelectorAll('button')]
                    .find(b => b.textContent.trim() === 'Save');
                save.click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "document.querySelector('.models-status')?.textContent.includes('deepseek-official')",
            ),
            timeout=STEP_TIMEOUT,
            label="models profile saved",
        )
        models_file = home / "models.yaml"
        check(
            "the Models profile is written to models.yaml",
            models_file.exists() and "gateway.example" in models_file.read_text() and "E2E Flash" in models_file.read_text(),
            models_file.read_text() if models_file.exists() else "missing",
        )

        # Add another catalog provider and give it a key.
        open_add_card()
        evaluate(
            smoke,
            dt,
            """(() => {
                const select = document.querySelector('.models-add-card select');
                select.value = 'openai';
                select.dispatchEvent(new Event('change', {bubbles: true}));
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                """[...document.querySelectorAll('.models-add-card button')]
                    .some(b => b.textContent.trim() === 'Add' && !b.disabled)""",
            ),
            timeout=STEP_TIMEOUT,
            label="add button enabled",
        )
        evaluate(
            smoke,
            dt,
            """(() => {
                [...document.querySelectorAll('.models-add-card button')]
                    .find(b => b.textContent.trim() === 'Add').click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "!!document.querySelector('.models-editor-card[data-provider=\"openai\"]')",
            ),
            timeout=STEP_TIMEOUT,
            label="openai draft editor",
        )
        evaluate(
            smoke,
            dt,
            """(() => {
                const editor = document.querySelector('.models-editor-card[data-provider="openai"]');
                const fields = editor.querySelectorAll('.models-field input');
                const setter = Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, 'value').set;
                setter.call(fields[0], 'https://openai.example/v1');
                fields[0].dispatchEvent(new Event('input', {bubbles: true}));
                setter.call(fields[1], 'sk-openai-e2e-987654');
                fields[1].dispatchEvent(new Event('input', {bubbles: true}));
                [...editor.querySelectorAll('button')]
                    .find(b => b.textContent.trim() === 'Save').click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "document.querySelector('.models-status')?.textContent.includes('openai')",
            ),
            timeout=STEP_TIMEOUT,
            label="openai profile saved",
        )
        written = models_file.read_text()
        check(
            "the added provider is persisted next to the active one",
            "openai:" in written
            and "OPENAI_API_KEY" in written
            and "sk-openai-e2e-987654" in credentials_file.read_text(),
            written,
        )

        # Backspace on a saved mask stages whole-key removal until Save; Cancel
        # preserves the key, a second pass removes it.
        def open_openai_editor():
            smoke.wait_until(
                lambda: evaluate(
                    smoke,
                    dt,
                    """(() => {
                        const row = document.querySelector('.models-row[data-provider="openai"]');
                        const edit = row && [...row.querySelectorAll('button')]
                            .find(b => b.textContent.trim() === 'Edit' && !b.disabled);
                        if (!edit) return false;
                        edit.click();
                        return true;
                    })()""",
                ),
                timeout=STEP_TIMEOUT,
                label="openai edit button",
            )
            smoke.wait_until(
                lambda: evaluate(
                    smoke,
                    dt,
                    "!!document.querySelector('.models-editor-card[data-provider=\"openai\"]')",
                ),
                timeout=STEP_TIMEOUT,
                label="openai editor",
            )

        def stage_key_removal():
            evaluate(
                smoke,
                dt,
                """(() => {
                    const editor = document.querySelector('.models-editor-card[data-provider="openai"]');
                    const input = editor.querySelector('input[autocomplete="new-password"]');
                    input.focus();
                    input.dispatchEvent(new KeyboardEvent('keydown', {key: 'Backspace', bubbles: true, cancelable: true}));
                    return editor.textContent;
                })()""",
            )
            smoke.wait_until(
                lambda: evaluate(
                    smoke,
                    dt,
                    """document.querySelector('.models-editor-card[data-provider="openai"]')?.textContent.includes('removed when you save')""",
                ),
                timeout=STEP_TIMEOUT,
                label="staged key removal",
            )

        open_openai_editor()
        stage_key_removal()
        evaluate(
            smoke,
            dt,
            """(() => {
                const editor = document.querySelector('.models-editor-card[data-provider="openai"]');
                [...editor.querySelectorAll('.models-actions button')]
                    .find(b => b.textContent.trim() === 'Cancel').click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "!document.querySelector('.models-editor-card[data-provider=\"openai\"]')",
            ),
            timeout=STEP_TIMEOUT,
            label="editor cancelled",
        )
        check(
            "cancel preserves a key staged for removal",
            "sk-openai-e2e-987654" in credentials_file.read_text(),
            credentials_file.read_text(),
        )

        open_openai_editor()
        stage_key_removal()
        evaluate(
            smoke,
            dt,
            """(() => {
                const editor = document.querySelector('.models-editor-card[data-provider="openai"]');
                [...editor.querySelectorAll('button')]
                    .find(b => b.textContent.trim() === 'Save').click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "!document.querySelector('.models-editor-card[data-provider=\"openai\"]')",
            ),
            timeout=STEP_TIMEOUT,
            label="key removal saved",
        )
        check(
            "saving a staged removal deletes the credential",
            "sk-openai-e2e-987654" not in credentials_file.read_text(),
            credentials_file.read_text(),
        )

        # The row offers a deletion confirmation and the write removes the
        # stored profile, restoring the catalog defaults.
        # The status text is written before `busy` clears, so the row buttons can
        # still be disabled here. Wait for an enabled Delete or the click is lost.
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                """(() => {
                    const row = document.querySelector('.models-row[data-provider="openai"]');
                    const remove = row && [...row.querySelectorAll('.models-row-head button')]
                        .find(b => b.textContent.trim() === 'Delete' && !b.disabled);
                    if (!remove) return false;
                    remove.click();
                    return true;
                })()""",
            ),
            timeout=STEP_TIMEOUT,
            label="delete button enabled",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "!!document.querySelector('.models-modal')",
            ),
            timeout=STEP_TIMEOUT,
            label="delete confirmation",
        )
        evaluate(
            smoke,
            dt,
            """(() => {
                const modal = document.querySelector('.models-modal');
                [...modal.querySelectorAll('button')]
                    .find(b => b.textContent.trim() === 'Delete').click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "!!document.querySelector('.models-status') && document.querySelector('.models-status').textContent.includes('removed')",
            ),
            timeout=STEP_TIMEOUT,
            label="provider removed",
        )
        check(
            "deleting a provider restores the catalog defaults",
            "openai:" not in models_file.read_text(),
            models_file.read_text(),
        )

        # A hand-declared provider: id, protocol, endpoint, key reference and
        # one model, all persisted through the same revision-fenced write.
        evaluate(smoke, dt, "window.__MODELS_URL = %s" % json.dumps(models_url))
        open_add_card()
        evaluate(
            smoke,
            dt,
            """(() => {
                [...document.querySelectorAll('.models-add-card .models-mode button')]
                    .find(b => b.textContent.trim() === 'Custom model API').click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                """[...document.querySelectorAll('.models-add-card button')]
                    .some(b => b.textContent.trim() === 'New custom provider')""",
            ),
            timeout=STEP_TIMEOUT,
            label="custom add panel",
        )
        evaluate(
            smoke,
            dt,
            """(() => {
                [...document.querySelectorAll('.models-add-card button')]
                    .find(b => b.textContent.trim() === 'New custom provider').click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "!!document.querySelector('.models-editor-card[data-provider=\"\"]')",
            ),
            timeout=STEP_TIMEOUT,
            label="custom provider card",
        )
        evaluate(
            smoke,
            dt,
            """(() => {
                const card = document.querySelector('.models-editor-card[data-provider=""]');
                const fields = card.querySelectorAll('.models-field input');
                const setter = Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, 'value').set;
                const set = (input, value) => {
                    setter.call(input, value);
                    input.dispatchEvent(new Event('input', {bubbles: true}));
                };
                set(fields[0], 'acme-gateway');
                set(fields[1], 'Acme Gateway');
                set(fields[2], window.__MODELS_URL);
                set(fields[3], 'sk-acme-e2e-123456');
                [...card.querySelectorAll('button')]
                    .find(b => b.textContent.trim() === 'Fetch available models').click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(smoke, dt, "!!document.querySelector('.models-picker')"),
            timeout=STEP_TIMEOUT,
            label="discovered model picker",
        )
        candidates = evaluate(smoke, dt, "document.querySelector('.models-picker')?.textContent || ''")
        check(
            "discovery lists the endpoint models",
            "acme-one" in candidates and "acme-two" in candidates,
            candidates,
        )
        evaluate(
            smoke,
            dt,
            """(() => {
                [...document.querySelectorAll('.models-picker button')]
                    .find(b => b.textContent.trim() === 'Update list').click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "document.querySelectorAll('.models-editor-card[data-provider=\"acme-gateway\"] .models-model-row').length === 2",
            ),
            timeout=STEP_TIMEOUT,
            label="custom model rows from discovery",
        )
        evaluate(
            smoke,
            dt,
            """(() => {
                const rows = document.querySelectorAll('.models-editor-card[data-provider="acme-gateway"] .models-model-block');
                rows[1].querySelector('button[title="remove this row"]').click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(smoke, dt, "!!document.querySelector('.models-modal')"),
            timeout=STEP_TIMEOUT,
            label="model deletion confirmation",
        )
        modal_text = evaluate(smoke, dt, "document.querySelector('.models-modal')?.textContent || ''")
        check("model deletion names the model", "acme-two" in modal_text, modal_text)
        evaluate(
            smoke,
            dt,
            """(() => {
                [...document.querySelectorAll('.models-modal button')]
                    .find(b => b.textContent.trim() === 'Cancel').click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "document.querySelectorAll('.models-editor-card[data-provider=\"acme-gateway\"] .models-model-row').length === 2",
            ),
            timeout=STEP_TIMEOUT,
            label="model deletion cancelled",
        )
        evaluate(
            smoke,
            dt,
            """(() => {
                const card = document.querySelector('.models-editor-card[data-provider="acme-gateway"]');
                card.querySelector('.models-model-block .models-expand').click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "!!document.querySelector('.models-editor-card[data-provider=\"acme-gateway\"] .models-reasoning')",
            ),
            timeout=STEP_TIMEOUT,
            label="custom model options expanded",
        )
        evaluate(
            smoke,
            dt,
            """(() => {
                const card = document.querySelector('.models-editor-card[data-provider="acme-gateway"]');
                const input = card.querySelector('.models-model-row > input');
                const setter = Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, 'value').set;
                setter.call(input, 'acme-one');
                input.dispatchEvent(new Event('input', {bubbles: true}));
                // Rows start collapsed; the caller expands the first one.
                card.querySelector('.models-reasoning input[type=checkbox]').click();
                // Choose the explicit normal retry policy; the draft starts
                // from the upstream defaults.
                card.querySelector('.models-retry summary').click();
                const mode = card.querySelector('.models-retry select');
                mode.value = 'normal';
                mode.dispatchEvent(new Event('change', {bubbles: true}));
                const retryMax = card.querySelector('.models-retry .models-field input');
                const retrySetter = Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, 'value').set;
                retrySetter.call(retryMax, '4');
                retryMax.dispatchEvent(new Event('input', {bubbles: true}));
                [...card.querySelectorAll('button')]
                    .find(b => b.textContent.trim() === 'Save').click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "document.querySelector('.models-status')?.textContent.includes('acme-gateway')",
            ),
            timeout=STEP_TIMEOUT,
            label="custom provider saved",
        )
        written = models_file.read_text()
        check(
            "a custom provider is persisted with its protocol, display name, model, reasoning levels and retry policy",
            "acme-gateway:" in written
            and "ACME_GATEWAY_API_KEY" in written
            and "Acme Gateway" in written
            and "acme-one" in written
            and "acme-two" in written
            and "reasoning_efforts" in written
            and "high" in written
            and "retry:" in written
            and "max_retries: 4" in written
            and "sk-acme-e2e-123456" in credentials_file.read_text(),
            written,
        )

        evaluate(
            smoke,
            dt,
            """[...document.querySelectorAll('dialog button')]
                .find(b => b.textContent.trim() === 'Close')?.click()""",
        )

        # Second turn: `edit` must show a -old/+new preview and change the file.
        send_prompt(SECOND_PROMPT)
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "document.querySelector('#messages')?.textContent.includes('Edited the notes.')",
            ),
            timeout=STEP_TIMEOUT,
            label="second answer",
        )
        transcript = evaluate(smoke, dt, "document.querySelector('#messages')?.textContent || ''")
        check("diff preview shows the removed line", "-old line" in transcript, transcript)
        check("diff preview shows the added line", "+new line" in transcript, transcript)
        notes = workspace / "notes.txt"
        check(
            "the edit really changed the file",
            notes.exists() and notes.read_text() == "new line\n",
            notes.read_text() if notes.exists() else "missing",
        )

        artifact = workspace / "artifact.txt"
        tool_ok = "✓ bash" in messages
        if nested_sandbox_unavailable():
            print("SKIP the tool really wrote the file (nested sandbox-exec unavailable)")
        else:
            check(
                "the tool really wrote the file",
                artifact.exists() and artifact.read_text().strip() == "e2e",
                (artifact.read_text() if artifact.exists() else "missing")
                + ("" if tool_ok else " (the bash tool reported an error; see messages)"),
            )

        # R14/R28: an external write reaches the open Models page through the
        # SSE feed; the snapshot refreshes behind an open editor without
        # discarding the typed draft.
        def models_api(method: str, path: str, body: object = None) -> object:
            request = urllib.request.Request(
                f"http://127.0.0.1:{serve_port}{path}",
                method=method,
                data=json.dumps(body).encode() if body is not None else None,
                headers={
                    "Authorization": f"Bearer {TOKEN}",
                    "Content-Type": "application/json",
                },
            )
            with urllib.request.urlopen(request) as response:
                return json.loads(response.read() or b"{}")

        # The Settings dialog was closed after the second turn; reopen it.
        evaluate(
            smoke,
            dt,
            """(() => {
                const button = [...document.querySelectorAll('header button')]
                    .find(b => b.textContent.trim() === 'Settings');
                if (!button) return false;
                button.click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "!!document.querySelector('dialog h3') && document.querySelector('dialog h3').textContent.trim() === 'Settings'",
            ),
            timeout=STEP_TIMEOUT,
            label="settings reopened",
        )
        evaluate(
            smoke,
            dt,
            """(() => {
                const tab = [...document.querySelectorAll('.settings-nav button')]
                    .find(b => b.textContent.trim() === 'Models');
                if (!tab) return false;
                tab.click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "!!document.querySelector('.models-row[data-provider=\"acme-gateway\"]')",
            ),
            timeout=STEP_TIMEOUT,
            label="custom provider row after reopen",
        )
        evaluate(
            smoke,
            dt,
            """(() => {
                const row = document.querySelector('.models-row[data-provider="acme-gateway"]');
                [...row.querySelectorAll('button')]
                    .find(b => b.textContent.trim() === 'Edit').click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "!!document.querySelector('.models-editor-card[data-provider=\"acme-gateway\"]')",
            ),
            timeout=STEP_TIMEOUT,
            label="custom provider editor",
        )
        evaluate(
            smoke,
            dt,
            """(() => {
                const card = document.querySelector('.models-editor-card[data-provider="acme-gateway"]');
                const field = [...card.querySelectorAll('.models-field')]
                    .find(f => f.querySelector('label')?.textContent.trim() === 'Display name');
                const input = field.querySelector('input');
                const setter = Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, 'value').set;
                setter.call(input, 'Draft Name');
                input.dispatchEvent(new Event('input', {bubbles: true}));
                return true;
            })()""",
        )
        snapshot = models_api("GET", "/v1/config/providers")
        row = next(
            (entry for entry in snapshot["providers"] if entry["id"] == "acme-gateway"),
            None,
        )
        assert row is not None, snapshot
        models_api(
            "PUT",
            "/v1/config/providers/acme-gateway",
            {
                "expected_revision": snapshot["revision"],
                "protocol": row["protocol"],
                "display_name": "External Name",
                "base_url": row["base_url"],
                "api_key_env": row["api_key_env"],
                "models": [
                    {
                        key: model[key]
                        for key in (
                            "id",
                            "name",
                            "context_window",
                            "max_tokens",
                            "input",
                            "reasoning_efforts",
                        )
                        if key in model
                    }
                    for model in row["models"]
                ],
                "retry": row["retry"],
            },
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "document.querySelector('.models-row[data-provider=\"acme-gateway\"] .models-name')?.textContent.trim() === 'External Name'",
            ),
            timeout=STEP_TIMEOUT,
            label="live snapshot refresh",
        )
        draft_name = evaluate(
            smoke,
            dt,
            """(() => {
                const card = document.querySelector('.models-editor-card[data-provider="acme-gateway"]');
                return [...card.querySelectorAll('.models-field')]
                    .find(f => f.querySelector('label')?.textContent.trim() === 'Display name')
                    .querySelector('input').value;
            })()""",
        )
        check(
            "live refresh keeps the open editor draft",
            draft_name == "Draft Name",
            f"draft={draft_name!r}",
        )
        evaluate(
            smoke,
            dt,
            """(() => {
                const card = document.querySelector('.models-editor-card[data-provider="acme-gateway"]');
                [...card.querySelectorAll('button')]
                    .find(b => b.textContent.trim() === 'Cancel').click();
                return true;
            })()""",
        )

        # R28: a stale revision is a 409. The SSE feed is blocked so the page
        # cannot merge the external write first; the save conflict must reload
        # the snapshot, keep the draft, and let a second save win.
        dt.call("Network.enable")
        dt.call(
            "Network.setBlockedURLs",
            {"urls": ["*/v1/config/providers/events*"]},
        )
        dt.call("Page.reload")
        smoke.wait_until(
            lambda: evaluate(smoke, dt, "!!document.querySelector('textarea')"),
            timeout=LOAD_TIMEOUT,
            label="web ui reloaded with the feed blocked",
        )
        evaluate(
            smoke,
            dt,
            """(() => {
                const button = [...document.querySelectorAll('header button')]
                    .find(b => b.textContent.trim() === 'Settings');
                if (!button) return false;
                button.click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "!!document.querySelector('dialog h3') && document.querySelector('dialog h3').textContent.trim() === 'Settings'",
            ),
            timeout=STEP_TIMEOUT,
            label="settings reopened for conflict",
        )
        evaluate(
            smoke,
            dt,
            """(() => {
                [...document.querySelectorAll('.settings-nav button')]
                    .find(b => b.textContent.trim() === 'Models').click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "!!document.querySelector('.models-row[data-provider=\"acme-gateway\"]')",
            ),
            timeout=STEP_TIMEOUT,
            label="models row for conflict",
        )
        evaluate(
            smoke,
            dt,
            """(() => {
                const row = document.querySelector('.models-row[data-provider="acme-gateway"]');
                [...row.querySelectorAll('button')]
                    .find(b => b.textContent.trim() === 'Edit').click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "!!document.querySelector('.models-editor-card[data-provider=\"acme-gateway\"]')",
            ),
            timeout=STEP_TIMEOUT,
            label="editor for conflict",
        )
        evaluate(
            smoke,
            dt,
            """(() => {
                const card = document.querySelector('.models-editor-card[data-provider="acme-gateway"]');
                const field = [...card.querySelectorAll('.models-field')]
                    .find(f => f.querySelector('label')?.textContent.trim() === 'Display name');
                const input = field.querySelector('input');
                const setter = Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, 'value').set;
                setter.call(input, 'Race Draft');
                input.dispatchEvent(new Event('input', {bubbles: true}));
                return true;
            })()""",
        )
        snapshot = models_api("GET", "/v1/config/providers")
        row = next(
            (entry for entry in snapshot["providers"] if entry["id"] == "acme-gateway"),
            None,
        )
        assert row is not None, snapshot
        models_api(
            "PUT",
            "/v1/config/providers/acme-gateway",
            {
                "expected_revision": snapshot["revision"],
                "protocol": row["protocol"],
                "display_name": "Race External",
                "base_url": row["base_url"],
                "api_key_env": row["api_key_env"],
                "models": [
                    {
                        key: model[key]
                        for key in (
                            "id",
                            "name",
                            "context_window",
                            "max_tokens",
                            "input",
                            "reasoning_efforts",
                        )
                        if key in model
                    }
                    for model in row["models"]
                ],
                "retry": row["retry"],
            },
        )
        evaluate(
            smoke,
            dt,
            """(() => {
                const card = document.querySelector('.models-editor-card[data-provider="acme-gateway"]');
                [...card.querySelectorAll('button')]
                    .find(b => b.textContent.trim() === 'Save').click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "(() => { const card = document.querySelector('.models-editor-card[data-provider=\"acme-gateway\"]'); return !!card && card.textContent.includes('changed elsewhere'); })()",
            ),
            timeout=STEP_TIMEOUT,
            label="revision conflict reported",
        )
        conflict_draft = evaluate(
            smoke,
            dt,
            """(() => {
                const card = document.querySelector('.models-editor-card[data-provider="acme-gateway"]');
                return [...card.querySelectorAll('.models-field')]
                    .find(f => f.querySelector('label')?.textContent.trim() === 'Display name')
                    .querySelector('input').value;
            })()""",
        )
        check(
            "a revision conflict keeps the draft after reloading the snapshot",
            conflict_draft == "Race Draft",
            f"draft={conflict_draft!r}",
        )
        dt.call("Network.setBlockedURLs", {"urls": []})
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                """(() => {
                    const card = document.querySelector('.models-editor-card[data-provider="acme-gateway"]');
                    const button = [...card.querySelectorAll('button')]
                        .find(b => b.textContent.trim() === 'Save');
                    return !!button && !button.disabled;
                })()""",
            ),
            timeout=STEP_TIMEOUT,
            label="save enabled after conflict reload",
        )
        evaluate(
            smoke,
            dt,
            """(() => {
                const card = document.querySelector('.models-editor-card[data-provider="acme-gateway"]');
                [...card.querySelectorAll('button')]
                    .find(b => b.textContent.trim() === 'Save').click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "!document.querySelector('.models-editor-card[data-provider=\"acme-gateway\"]')",
            ),
            timeout=STEP_TIMEOUT,
            label="second save after conflict",
        )

        # Queue dock: a follow-up typed while the running turn waits for tool
        # approval sits in the local queue and is sent when that turn settles.
        # The queued turn's cassette call runs `todo`, feeding the plan dock.
        evaluate(smoke, dt, "document.querySelector('.settings-close')?.click()")
        smoke.wait_until(
            lambda: evaluate(smoke, dt, "!document.querySelector('dialog.settings-dialog')"),
            timeout=STEP_TIMEOUT,
            label="settings closed",
        )
        # The earlier live-refresh checks reloaded the page, so reopen the
        # journaled session before driving the composer.
        evaluate(smoke, dt, "document.querySelector('.session-row .session')?.click()")
        smoke.wait_until(
            lambda: evaluate(
                smoke, dt, "document.querySelectorAll('.chat-node.message').length >= 2"
            ),
            timeout=STEP_TIMEOUT,
            label="session reopened",
        )
        send_prompt("queued first")
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "[...document.querySelectorAll('dialog h3')].some(h => h.textContent.includes('Approval'))",
            ),
            timeout=STEP_TIMEOUT,
            label="queue approval dialog",
        )
        # Reordering the queue: two parked messages, move the second above the
        # first, verify the DOM and the persisted file, then clear both.
        def queue_message(value: str) -> None:
            evaluate(
                smoke,
                dt,
                """(() => {
                    const ta = document.querySelector('textarea');
                    const setter = Object.getOwnPropertyDescriptor(
                        window.HTMLTextAreaElement.prototype, 'value').set;
                    setter.call(ta, %s);
                    ta.dispatchEvent(new Event('input', {bubbles: true}));
                    document.querySelector('button[type=submit]').click();
                    return true;
                })()"""
                % json.dumps(value),
            )
            smoke.wait_until(
                lambda: evaluate(
                    smoke,
                    dt,
                    "document.querySelector('[data-testid=queue-dock]')?.innerText.includes(%s)"
                    % json.dumps(value),
                ),
                timeout=STEP_TIMEOUT,
                label=f"queued {value}",
            )

        queue_message("alpha queued")
        queue_message("beta queued")
        evaluate(
            smoke,
            dt,
            """(() => {
                const rows = document.querySelectorAll('.queue-dock-item');
                rows[1].querySelector('[title="Move up"]').click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "[...document.querySelectorAll('.queue-dock-text')].map(n => n.textContent).join('|') === 'beta queued|alpha queued'",
            ),
            timeout=STEP_TIMEOUT,
            label="reordered queue",
        )
        check("the queue order can be changed", True)
        # The file already names both prompts before the reorder is flushed, so
        # wait for the *order*, not for the presence of the two strings.
        def queue_order_flushed() -> bool:
            try:
                text = next((home / "sessions").glob("*/queue.json")).read_text()
            except (OSError, StopIteration):
                return False
            return (
                "beta queued" in text
                and "alpha queued" in text
                and text.index("beta queued") < text.index("alpha queued")
            )

        smoke.wait_until(
            queue_order_flushed,
            timeout=STEP_TIMEOUT,
            label="reordered queue persisted",
        )
        reordered = next((home / "sessions").glob("*/queue.json")).read_text()
        check(
            "the reordered queue is persisted in order",
            reordered.index("beta queued") < reordered.index("alpha queued"),
            reordered[:200],
        )
        evaluate(
            smoke,
            dt,
            "document.querySelectorAll('.queue-dock-item')[0]?.querySelector('.queue-dock-edit')?.click()",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "document.querySelector('textarea')?.value === 'beta queued' && document.querySelectorAll('.queue-dock-item').length === 1",
            ),
            timeout=STEP_TIMEOUT,
            label="edited queued message",
        )
        check("a queued message can be pulled back into the composer", True)
        evaluate(
            smoke,
            dt,
            """(() => {
                const ta = document.querySelector('textarea');
                const setter = Object.getOwnPropertyDescriptor(
                    window.HTMLTextAreaElement.prototype, 'value').set;
                setter.call(ta, '');
                ta.dispatchEvent(new Event('input', {bubbles: true}));
                return true;
            })()""",
        )
        evaluate(smoke, dt, "document.querySelector('.queue-dock-clear')?.click()")
        smoke.wait_until(
            lambda: evaluate(smoke, dt, "!document.querySelector('[data-testid=queue-dock]')"),
            timeout=STEP_TIMEOUT,
            label="queue cleared",
        )
        check("Clear empties the queue", True)

        evaluate(
            smoke,
            dt,
            """(() => {
                const ta = document.querySelector('textarea');
                const setter = Object.getOwnPropertyDescriptor(
                    window.HTMLTextAreaElement.prototype, 'value').set;
                setter.call(ta, 'queued second');
                ta.dispatchEvent(new Event('input', {bubbles: true}));
                document.querySelector('button[type=submit]').click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(smoke, dt, "!!document.querySelector('[data-testid=queue-dock]')"),
            timeout=STEP_TIMEOUT,
            label="queue dock",
        )
        queued_state = json.loads(
            evaluate(
                smoke,
                dt,
                """(() => {
                    const dock = document.querySelector('[data-testid=queue-dock]');
                    return JSON.stringify({
                        dock: dock ? dock.innerText : '',
                        label: document.querySelector('button[type=submit]').textContent.trim(),
                    });
                })()""",
            )
        )
        check(
            "a follow-up submitted while a turn runs waits in the queue dock",
            "queued second" in queued_state["dock"],
            queued_state,
        )
        check(
            "the send action becomes a queue action while a turn runs",
            queued_state["label"] == "Queue",
            queued_state,
        )
        smoke.wait_until(
            lambda: queue_file_contains("queued second"),
            timeout=STEP_TIMEOUT,
            label="queued turn persisted",
        )
        check("the queued turn is persisted next to the journal", True)
        evaluate(
            smoke,
            dt,
            """[...document.querySelectorAll('dialog button')]
                .find(b => b.textContent.trim() === 'Allow')?.click()""",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke, dt, "!document.querySelector('[data-testid=queue-dock]')"
            ),
            timeout=STEP_TIMEOUT,
            label="queue drained",
        )
        users = evaluate(
            smoke,
            dt,
            "[...document.querySelectorAll('.chat-node.message.user')].map(n => n.textContent).join('|')",
        )
        check("the queued message is sent after the running turn", "queued second" in users, users)
        smoke.wait_until(
            lambda: queue_file_is_empty(),
            timeout=STEP_TIMEOUT,
            label="queue file drained",
        )
        check("the persisted queue drains after sending", True)
        check("the running message keeps its own turn", "queued first" in users, users)
        smoke.wait_until(
            lambda: evaluate(smoke, dt, "!!document.querySelector('[data-testid=todo-panel]')"),
            timeout=STEP_TIMEOUT,
            label="plan dock",
        )
        evaluate(
            smoke,
            dt,
            "document.querySelector('[data-testid=todo-panel] .todo-dock-head')?.click()",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "document.querySelector('.todo-dock-list')?.innerText.includes('drain after done')",
            ),
            timeout=STEP_TIMEOUT,
            label="plan dock expanded",
        )
        todo_panel = evaluate(
            smoke,
            dt,
            "(() => { const p = document.querySelector('[data-testid=todo-panel]'); return p ? p.innerText : ''; })()",
        )
        check(
            "the plan dock lists the todo tool state",
            "queue the follow-up" in todo_panel and "drain after done" in todo_panel,
            todo_panel,
        )

        # Auto review: the same bash call would open an approval dialog under
        # workspace-write; with the reviewer it runs without asking, and the
        # decision lands in the durable audit file.
        evaluate(
            smoke,
            dt,
            "document.querySelector('.access-chip')?.click()",
        )
        smoke.wait_until(
            lambda: evaluate(smoke, dt, "!!document.querySelector('.access-menu')"),
            timeout=STEP_TIMEOUT,
            label="access menu",
        )
        evaluate(
            smoke,
            dt,
            """(() => {
                const option = [...document.querySelectorAll('.access-option')]
                    .find(b => b.textContent.includes('Auto review'));
                if (!option || option.disabled) return false;
                option.click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "document.querySelector('.access-chip')?.textContent.includes('Auto review')",
            ),
            timeout=STEP_TIMEOUT,
            label="auto review chip",
        )
        send_prompt("auto review check")
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "document.querySelector('#messages')?.textContent.includes('Auto review passed.')",
            ),
            timeout=STEP_TIMEOUT,
            label="auto review answer",
        )
        check(
            "auto review runs the tool without asking the user",
            evaluate(smoke, dt, "!document.querySelector('dialog[aria-modal]')") is True,
        )
        audit_path = home / "review-audit.jsonl"
        smoke.wait_until(lambda: audit_path.exists(), timeout=STEP_TIMEOUT, label="review audit")
        audit_lines = audit_path.read_text().strip().splitlines()
        audit_entry = json.loads(audit_lines[-1]) if audit_lines else {}
        check(
            "the reviewer decision is audited",
            audit_entry.get("tool") == "bash"
            and audit_entry.get("allow") is True
            and "workspace" in (audit_entry.get("reason") or ""),
            audit_entry,
        )

        # The composer draft is per session and survives a reload.
        evaluate(
            smoke,
            dt,
            """(() => {
                const textarea = document.querySelector('textarea');
                const setter = Object.getOwnPropertyDescriptor(
                    window.HTMLTextAreaElement.prototype, 'value').set;
                setter.call(textarea, 'draft survives reload');
                textarea.dispatchEvent(new Event('input', {bubbles: true}));
                return true;
            })()""",
        )
        href = evaluate(smoke, dt, "location.href")
        dt.call("Page.navigate", {"url": href})
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "document.readyState === 'complete' && document.querySelectorAll('.session').length >= 1",
            ),
            timeout=STEP_TIMEOUT,
            label="reloaded session list",
        )
        evaluate(smoke, dt, "document.querySelector('.session')?.click()")
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "document.querySelector('textarea')?.value === 'draft survives reload'",
            ),
            timeout=STEP_TIMEOUT,
            label="restored draft",
        )
        check("the composer draft survives a reload", True)
        evaluate(
            smoke,
            dt,
            """(() => {
                const textarea = document.querySelector('textarea');
                const setter = Object.getOwnPropertyDescriptor(
                    window.HTMLTextAreaElement.prototype, 'value').set;
                setter.call(textarea, '');
                textarea.dispatchEvent(new Event('input', {bubbles: true}));
                return true;
            })()""",
        )

        sessions = json.loads(
            urllib.request.urlopen(
                urllib.request.Request(
                    f"http://127.0.0.1:{serve_port}/v1/sessions",
                    headers={"Authorization": f"Bearer {TOKEN}"},
                )
            ).read()
        )
        check("session is journaled", len(sessions.get("sessions", sessions)) >= 1, sessions)
        session_id = sessions["sessions"][0]["id"]
        exported = urllib.request.urlopen(
            f"http://127.0.0.1:{serve_port}/v1/sessions/{session_id}/export?token={TOKEN}"
        ).read().decode()
        check(
            "the session exports as markdown",
            "# " in exported and "## User" in exported and "## Assistant" in exported,
            exported[:160],
        )
        check(
            "the sidebar offers the export link",
            evaluate(smoke, dt, "!!document.querySelector('.sidebar-export')") is True,
        )

        # Deleting the only session closes the chat and removes the journal.
        evaluate(smoke, dt, "document.querySelector('.session-delete')?.click()")
        smoke.wait_until(
            lambda: evaluate(smoke, dt, "!!document.querySelector('.confirm-dialog')"),
            timeout=STEP_TIMEOUT,
            label="delete confirmation",
        )
        evaluate(smoke, dt, "document.querySelector('.confirm-dialog button.primary').click()")
        smoke.wait_until(
            lambda: evaluate(smoke, dt, "document.querySelectorAll('.session').length === 0"),
            timeout=STEP_TIMEOUT,
            label="deleted session row",
        )
        check(
            "deleting a session removes its row",
            "session deleted" in evaluate(smoke, dt, "document.querySelector('#status')?.innerText || ''"),
        )
        check(
            "deleting the open session closes the chat",
            evaluate(smoke, dt, "!!document.querySelector('.empty-hero')") is True,
        )
        remaining = json.loads(
            urllib.request.urlopen(
                urllib.request.Request(
                    f"http://127.0.0.1:{serve_port}/v1/sessions",
                    headers={"Authorization": f"Bearer {TOKEN}"},
                )
            ).read()
        )["sessions"]
        check("the deleted session is gone from the server", len(remaining) == 0, remaining)

        # Regression: after the empty shell (all sessions deleted), the first
        # send must create a session and dispatch; it used to say "no session"
        # until the user switched sessions. Run it last so the probe turn does
        # not consume the cassette sequence the main scenario depends on.
        evaluate(
            smoke,
            dt,
            """(() => {
                const ta = document.querySelector('textarea');
                const setter = Object.getOwnPropertyDescriptor(
                    window.HTMLTextAreaElement.prototype, 'value').set;
                setter.call(ta, 'first message from the empty shell');
                ta.dispatchEvent(new Event('input', {bubbles: true}));
                document.querySelector('button[type=submit]').click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(smoke, dt, "document.querySelectorAll('.session').length >= 1"),
            timeout=STEP_TIMEOUT,
            label="session created by the first send",
        )
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "document.querySelectorAll('.chat-node.message.user').length >= 1",
            ),
            timeout=STEP_TIMEOUT,
            label="first message shown",
        )
        check("first send from the empty shell creates a session", True)
        check(
            "first send dispatches the turn",
            "first message from the empty shell"
            in evaluate(
                smoke,
                dt,
                "document.querySelector('.chat-node.message.user')?.innerText || ''",
            ),
        )

        # The Models tab follows `ui.language`, so the same bundle rendered
        # against a Russian home must show Russian labels. The shell stays
        # English; only the Models section is translated.
        (ru_home / "cassette.json").write_text(json.dumps(CASSETTE))
        (ru_home / "config.yaml").write_text(
            "version: 1\n"
            "model:\n"
            "  provider: deepseek-account\n"
            "  name: deepseek-flash\n"
            "ui:\n"
            "  language: ru\n"
        )
        ru_port = smoke.free_port()
        ru_server = start_serve(binary, ru_home, workspace, ru_port, ru_home / "cassette.json")
        dt.call("Page.navigate", {"url": f"http://127.0.0.1:{ru_port}/?token={TOKEN}"})
        smoke.wait_until(
            lambda: evaluate(smoke, dt, "!!document.querySelector('textarea')"),
            timeout=LOAD_TIMEOUT,
            label="web ui loaded in russian",
        )
        evaluate(
            smoke,
            dt,
            """(() => {
                const button = [...document.querySelectorAll('header button')]
                    .find(b => b.textContent.trim() === 'Settings');
                if (!button) return false;
                button.click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(smoke, dt, "!!document.querySelector('.settings-nav button')"),
            timeout=STEP_TIMEOUT,
            label="settings dialog in russian",
        )
        evaluate(
            smoke,
            dt,
            """(() => {
                const tab = [...document.querySelectorAll('.settings-nav button')]
                    .find(b => b.textContent.trim() === 'Models');
                if (!tab) return false;
                tab.click();
                return true;
            })()""",
        )
        smoke.wait_until(
            lambda: evaluate(smoke, dt, "!!document.querySelector('.models-section')"),
            timeout=STEP_TIMEOUT,
            label="models section in russian",
        )
        # The section paints before the providers arrive, so wait for the
        # catalog row instead of reading the placeholder text.
        smoke.wait_until(
            lambda: evaluate(
                smoke,
                dt,
                "!!document.querySelector('.models-row[data-provider=\\\"deepseek-account\\\"]')",
            ),
            timeout=STEP_TIMEOUT,
            label="russian catalog provider row",
        )
        russian = evaluate(
            smoke,
            dt,
            """(() => {
                const section = document.querySelector('.models-section');
                return section ? section.innerText : '';
            })()""",
        )
        cyrillic = any('\u0400' <= ch <= '\u04FF' for ch in (russian or ''))
        check("models tab follows ui.language=ru", cyrillic, (russian or '')[:200])
        check(
            "russian models tab keeps the wire route values",
            "deepseek-account" in (russian or ''),
            (russian or '')[:200],
        )


        dt.close()
    except Exception as error:  # noqa: BLE001 - e2e reports the failure verbatim
        failures.append(f"exception: {error}")
        print(f"::error::web-e2e: exception: {error}")
        print(f"FAIL exception: {error}")
        try:
            state = evaluate(
                smoke,
                dt,
                """JSON.stringify({
                    href: location.href,
                    ready: document.readyState,
                    status: document.querySelector('#status')?.textContent || '',
                    messages: document.querySelector('#messages')?.textContent || '',
                    body: document.body.innerText.slice(0, 400),
                })""",
            )
            print(f"  state={state}")
        except Exception:  # noqa: BLE001 - best effort diagnostics
            print("  diagnostics unavailable (page or DevTools target is gone)")
    finally:
        if model_server is not None:
            model_server.shutdown()
            model_server.server_close()
        for process in (smoke_chrome, smoke_server, ru_server):
            if process is not None and process.poll() is None:
                process.terminate()
                try:
                    process.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    process.kill()
        if not args.keep:
            for path in (home, ru_home, workspace, profile):
                shutil.rmtree(path, ignore_errors=True)

    print(f"web-e2e: {checks - len(failures)}/{checks} checks passed")
    return 0 if not failures else 1


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", default=str(ROOT / "target" / "debug" / "dshr"))
    parser.add_argument("--keep", action="store_true", help="keep temp dirs for debugging")
    parser.add_argument(
        "--screenshots",
        default=None,
        help="directory for manual review PNGs (01-empty, 02-chat, 03-settings)",
    )
    return run(parser.parse_args())


if __name__ == "__main__":
    sys.exit(main())
