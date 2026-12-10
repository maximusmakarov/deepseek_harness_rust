#!/usr/bin/env python3
"""Count `.unwrap()`/`.expect()` outside `#[cfg(test)]` blocks.

W4 guard: production paths must not use panics as error handling. Test code is
reported separately and is not gated. `--check` fails when a production site is
found; annotate an intentional invariant with `// unwrap-audit: allow` on the
same line.
"""
from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PATTERN = re.compile(r"\.(?:unwrap|expect)\s*\(")
TEST_ATTR = re.compile(r"#\[cfg\([^]]*\btest\b")


def scan(path: Path) -> tuple[int, int]:
    depth = 0
    test_depth: int | None = None
    pending_test = False
    production = 0
    tests = 0
    for line in path.read_text(errors="ignore").splitlines():
        if TEST_ATTR.search(line):
            pending_test = True
        hits = len(PATTERN.findall(line))
        if hits and "unwrap-audit: allow" not in line:
            if test_depth is not None or pending_test:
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
    return production, tests


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--check", action="store_true", help="fail on any production panic site")
    args = parser.parse_args()
    rows = []
    for path in sorted((ROOT / "crates").glob("*/src/**/*.rs")):
        production, tests = scan(path)
        if production or tests:
            rows.append((production, tests, path.relative_to(ROOT)))
    production = sum(row[0] for row in rows)
    tests = sum(row[1] for row in rows)
    print(f"{'prod':>5} {'test':>5}  file")
    for prod, test, path in sorted(rows, reverse=True):
        if prod:
            print(f"{prod:5} {test:5}  {path}")
    print(f"\nproduction={production} test={tests} files={len(rows)}")
    if args.check and production:
        print("W4: production .unwrap()/.expect() sites found", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
