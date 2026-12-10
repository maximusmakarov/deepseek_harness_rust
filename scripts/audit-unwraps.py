#!/usr/bin/env python3
"""Count panic sites outside `#[cfg(test)]` blocks.

W4 guard: production paths must not use panics as error handling. Counted sites
are `.unwrap()`, `.expect()` and the `panic!`/`unreachable!`/`todo!`/
`unimplemented!` macros. Test code is reported separately and is not gated.
`--check` fails when a production site is found; annotate an intentional
invariant with `// unwrap-audit: allow` on the same line.
"""
from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PATTERN = re.compile(r"\.(?:unwrap|expect)\s*\(")
PANIC = re.compile(r"\b(?:panic|unreachable|todo|unimplemented)!\s*\(")
TEST_ATTR = re.compile(r"#\[cfg\([^]]*\btest\b")


TEST_FILE_MARKER = "// unwrap-audit: test-file"
# A production suppression must carry a reason; "allow" alone is not accepted.
ALLOW = re.compile(r"unwrap-audit: allow\s+\S.{7,}")


def scan(path: Path) -> tuple[int, int, int]:
    """Returns (production, test, suppressed) panic-site counts."""
    text = path.read_text(errors="ignore")
    if TEST_FILE_MARKER in "\n".join(text.splitlines()[:3]):
        # The marker is only honoured for files that are test modules by name;
        # otherwise it would silently hide production code.
        if "tests" not in path.name:
            print(
                f"audit: {path}: test-file marker on a non-test file is ignored",
                file=sys.stderr,
            )
        else:
            return 0, len(PATTERN.findall(text)) + len(PANIC.findall(text)), 0
    depth = 0
    test_depth: int | None = None
    pending_test = False
    production = 0
    tests = 0
    suppressed = 0
    for line in text.splitlines():
        if TEST_ATTR.search(line):
            pending_test = True
        hits = len(PATTERN.findall(line)) + len(PANIC.findall(line))
        if hits:
            if ALLOW.search(line):
                suppressed += hits
            elif test_depth is not None or pending_test:
                tests += hits
            else:
                production += hits
        code = re.sub(r"//.*", "", line)
        for ch in code:
            if ch == "{":
                depth += 1
                if pending_test:
                    test_depth = depth
                    pending_test = False
            elif ch == "}":
                if test_depth is not None and depth == test_depth:
                    test_depth = None
                depth -= 1
    return production, tests, suppressed


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--check", action="store_true", help="fail on any production panic site")
    args = parser.parse_args()
    rows = []
    for path in sorted((ROOT / "crates").glob("*/src/**/*.rs")):
        production, tests, suppressed = scan(path)
        if production or tests or suppressed:
            rows.append((production, tests, suppressed, path.relative_to(ROOT)))
    production = sum(row[0] for row in rows)
    tests = sum(row[1] for row in rows)
    suppressed = sum(row[2] for row in rows)
    print(f"{'prod':>5} {'test':>5}  file")
    for prod, test, suppressed, path in sorted(rows, reverse=True):
        if prod:
            print(f"{prod:5} {test:5} {suppressed:5}  {path}")
    print(
        f"\nproduction={production} test={tests} suppressed={suppressed} files={len(rows)}"
    )
    if args.check and production:
        print("W4: production panic sites (.unwrap()/.expect()/panic!) found", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
