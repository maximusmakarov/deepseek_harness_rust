# Vendored pdf-extract 0.12.1 (dshr patch)

Upstream: <https://github.com/jrmuizel/pdf-extract> (MIT, see LICENSE), crate
`pdf-extract 0.12.1`. Changes against the published crate:

- `lopdf` is bumped from `0.42` to `0.48`, which uses `skrifa` for font parsing
  instead of the unmaintained `ttf-parser` (RUSTSEC-2026-0192); upstream still
  pins `0.42` as of 2026-12-09;
- `Document::get_page_content` no longer returns `Result` in 0.48, so the
  `.unwrap()` at its call site is gone;
- the unused `postscript` dependency is dropped (0.48's Type1 handling no longer
  needs it), and the crate caps its own lints (`#![allow(warnings,
  clippy::all)]`) so the vendored code cannot fail the dshr lint gate.

The rest of `src/` is the published upstream source.

Refresh procedure: download the crate tarball, replace `src/`, re-apply the
single `lopdf` version edit, and run the server PDF attachment test.
