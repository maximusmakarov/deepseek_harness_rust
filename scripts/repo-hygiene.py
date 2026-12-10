#!/usr/bin/env python3
"""Repository hygiene gate (W9).

Fails when the git index contains something that should never be committed —
build output (`target/`), caches, editor state, secrets — and prints the local
size report the audit asked about. The size numbers are informational: `target/`
and `.git` are local artifacts, and cleaning them is a per-machine decision, not
a CI gate.

    python3 scripts/repo-hygiene.py           # check + sizes
    python3 scripts/repo-hygiene.py --check   # check only (CI)

Exit codes: 0 clean, 1 hygiene violation.
"""

from __future__ import annotations

import argparse
import subprocess
import sys
from pathlib import Path

JUNK_PARTS = {"target", "__pycache__", ".openidea", "node_modules"}
JUNK_SUFFIXES = (".rlib", ".rmeta", ".dylib", ".so", ".o", ".a", ".pyc")
SECRET_ALLOWED = {".env.example"}
SECRET_PREFIXES = (".env", ".credentials")
BIG_TRACKED_BYTES = 20 * 1024 * 1024


def tracked() -> list[str]:
    out = subprocess.run(
        ["git", "ls-files", "-z"], check=True, capture_output=True, text=True
    ).stdout
    return [path for path in out.split("\0") if path]


def violations(paths: list[str]) -> list[str]:
    problems: list[str] = []
    for path in paths:
        parts = Path(path).parts
        name = parts[-1] if parts else path
        if any(part in JUNK_PARTS for part in parts):
            problems.append(f"build/cache output tracked: {path}")
        if name == ".DS_Store":
            problems.append(f"macOS metadata tracked: {path}")
        if name not in SECRET_ALLOWED and name.startswith(SECRET_PREFIXES):
            problems.append(f"secret file tracked: {path}")
        if name.endswith(JUNK_SUFFIXES):
            problems.append(f"binary build artifact tracked: {path}")
        try:
            size = Path(path).stat().st_size
        except OSError:
            continue
        if size > BIG_TRACKED_BYTES:
            problems.append(f"large file tracked ({size // (1024 * 1024)} MiB): {path}")
    return problems


def du(path: str) -> str:
    try:
        out = subprocess.run(
            ["du", "-sh", path], check=True, capture_output=True, text=True
        ).stdout
    except (subprocess.CalledProcessError, FileNotFoundError):
        return "n/a"
    return out.split("\t")[0]


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="skip the size report")
    args = parser.parse_args()

    paths = tracked()
    problems = violations(paths)
    if not args.check:
        tracked_bytes = sum(Path(path).stat().st_size for path in paths if Path(path).is_file())
        print(
            f"tracked: {len(paths)} files, {tracked_bytes // 1024} KiB; "
            f"target {du('target')}, .git {du('.git')}, dist {du('dist')} "
            "(the last three are local and ignored)"
        )
    if problems:
        print("repository hygiene violations:", file=sys.stderr)
        for problem in problems:
            print(f"  {problem}", file=sys.stderr)
        return 1
    print("repository hygiene: clean")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
