#!/usr/bin/env bash
set -euo pipefail
# firmware-version-tests.sh — host unit tests for build_support/firmware_version.rs.
#
# The firmware version (with its FIRMWARE_VERSION_OVERRIDE check) is resolved in the build
# scripts, which cargo never tests, and the firmware crates cannot `cargo test` on the host. The logic therefore lives
# in one self-contained file that this script compiles with plain `rustc --test`.
#
# Quiet on success — one summary line, since this runs on every `just verify`.
# Pass -v (or set VERBOSE=1) to list each case.
#
# Usage: scripts/firmware-version-tests.sh [-v]

verbose="${VERBOSE:-0}"
if [ "${1:-}" = "-v" ]; then
    verbose=1
fi

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
bin="$ROOT_DIR/tmp/firmware-version-tests"
mkdir -p "$ROOT_DIR/tmp"

rustc --edition 2021 --test "$ROOT_DIR/build_support/firmware_version.rs" -o "$bin"
if [ "$verbose" = "1" ]; then
    "$bin"
else
    output="$("$bin" 2>&1)" || { printf '%s\n' "$output" >&2; exit 1; }
    summary="$(printf '%s\n' "$output" | grep -E '^test result:' || true)"
    if [ -z "$summary" ]; then
        printf 'firmware-version: no "test result:" line in the test output:\n%s\n' "$output" >&2
        exit 1
    fi
    printf 'firmware-version: %s\n' "$summary"
fi
