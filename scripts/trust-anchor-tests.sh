#!/usr/bin/env bash
set -euo pipefail
# trust-anchor-tests.sh — host unit tests for build_support/trust_anchor.rs.
#
# The trust anchor is checked in build.rs, which cargo never tests, and
# the firmware crate cannot `cargo test` on the host. The logic therefore lives
# in one self-contained file that this script compiles with plain `rustc --test`.
#
# Quiet on success — one summary line, since this runs on every `just verify`.
# Pass -v (or set VERBOSE=1) to list each case.
#
# Usage: scripts/trust-anchor-tests.sh [-v]

verbose="${VERBOSE:-0}"
if [ "${1:-}" = "-v" ]; then
    verbose=1
fi

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
bin="$ROOT_DIR/tmp/trust-anchor-tests"
mkdir -p "$ROOT_DIR/tmp"

rustc --edition 2021 --test "$ROOT_DIR/build_support/trust_anchor.rs" -o "$bin"
# The stand-in's pin is checked against the file itself; the test binary cannot hash.
CHECK_ONLY_FINGERPRINT="$(openssl x509 -in "$ROOT_DIR/build_support/check-only-root.crt" -noout -fingerprint -sha256 | sed 's/^.*=//')"
export CHECK_ONLY_FINGERPRINT
if [ "$verbose" = "1" ]; then
    "$bin"
else
    output="$("$bin" 2>&1)" || { printf '%s\n' "$output" >&2; exit 1; }
    summary="$(printf '%s\n' "$output" | grep -E '^test result:' || true)"
    if [ -z "$summary" ]; then
        printf 'trust-anchor: no "test result:" line in the test output:\n%s\n' "$output" >&2
        exit 1
    fi
    printf 'trust-anchor: %s\n' "$summary"
fi
