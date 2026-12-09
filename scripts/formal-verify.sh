#!/usr/bin/env bash
# Runs the project's formal verification lanes.
#
#   ./scripts/formal-verify.sh                 # TLA+ always; Anneal when available
#   ./scripts/formal-verify.sh --tla           # TLA+ only
#   ./scripts/formal-verify.sh --anneal        # Anneal only
#   ./scripts/formal-verify.sh --require-anneal
#
# Anneal's alpha toolchain is x86-64 Linux only.  On macOS (or any non-Linux
# host) the Anneal lane is skipped with a clear message unless
# --require-anneal is passed.  The TLA+ lane only needs a JDK 17+ and
# tla2tools.jar (see formal/run_tlc.sh).
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
mode="all"
require_anneal=0

while [ "$#" -gt 0 ]; do
  case "$1" in
    --tla) mode="tla" ;;
    --anneal) mode="anneal" ;;
    --all) mode="all" ;;
    --require-anneal) require_anneal=1 ;;
    -h|--help)
      sed -n '2,12p' "$0"
      exit 0
      ;;
    *)
      echo "unknown argument: $1" >&2
      exit 2
      ;;
  esac
  shift
done

if [ "$mode" = "tla" ] && [ "$require_anneal" -eq 1 ]; then
  echo "--require-anneal cannot be combined with --tla" >&2
  exit 2
fi

# Only ever remove a dedicated absolute directory: reject /, $HOME, ., .. and
# top-level paths, so a mistyped ANNEAL_ARTIFACTS cannot delete real data.
clean_artifacts() {
  local path="$1"
  case "$path" in
    ""|"/"|"."|".."|"$HOME"|*"/../"*|*"/..")
      echo "anneal: refusing to remove unsafe ANNEAL_ARTIFACTS=$path" >&2
      return 2
      ;;
  esac
  if [ "${path#/}" = "$path" ]; then
    echo "anneal: ANNEAL_ARTIFACTS must be absolute: $path" >&2
    return 2
  fi
  case "$(dirname "$path")" in
    "/")
      echo "anneal: refusing to remove a top-level ANNEAL_ARTIFACTS=$path" >&2
      return 2
      ;;
  esac
  rm -rf -- "$path"
}

run_tla() {
  echo "== TLA+ models"
  "$root/formal/run_tlc.sh"
}

run_anneal() {
  echo "== Anneal (Lean 4)"
  if [ "$(uname -s)" != "Linux" ] || [ "$(uname -m)" != "x86_64" ]; then
    echo "anneal: skipped: the alpha toolchain requires x86-64 Linux (host: $(uname -s)/$(uname -m))." >&2
    echo "anneal: run this lane in the formal-verification CI job or a Linux x86_64 VM." >&2
    [ "$require_anneal" -eq 1 ] && return 2
    return 0
  fi
  if ! command -v cargo-anneal >/dev/null 2>&1; then
    echo "anneal: skipped: cargo-anneal is not installed." >&2
    echo "anneal: cargo install cargo-anneal --version 0.2.0-alpha.16 --locked" >&2
    echo "anneal: cargo anneal setup" >&2
    [ "$require_anneal" -eq 1 ] && return 2
    return 0
  fi

  # Let cargo-anneal use its installed bundle: passing --capture/--sysroot/
  # --lean explicitly disables the prebuilt Lean cache and recompiles the
  # whole theory from source on every run.
  local args=(--request "$root/formal/anneal/request.json")
  if [ -n "${ANNEAL_RECEIPT:-}" ]; then
    args+=(--receipt-out "$ANNEAL_RECEIPT")
  fi
  if [ -n "${ANNEAL_ARTIFACTS:-}" ]; then
    clean_artifacts "$ANNEAL_ARTIFACTS" || return 2
    args+=(--artifacts "$ANNEAL_ARTIFACTS")
  fi
  cargo anneal verify "${args[@]}"
}

case "$mode" in
  tla) run_tla ;;
  anneal) run_anneal ;;
  all)
    run_tla
    run_anneal
    ;;
esac
