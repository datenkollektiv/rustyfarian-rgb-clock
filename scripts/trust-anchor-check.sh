#!/usr/bin/env bash
set -euo pipefail
# trust-anchor-check.sh — cross-check a trust-anchor file with openssl: is it the fleet root R1?
#
# The `ddi-lab` and `fleet` images trust exactly one CA, the fleet root R1 (ADR-010), supplied
# at build time through FLEET_ROOT_CERT (default: the git-ignored certs/fleet-root-r1.crt).
# The build scripts already pin its fingerprint (build_support/trust_anchor.rs); this is the
# independent openssl check for an operator who receives a new copy. The fingerprint below
# is the one in the fleet's ceremony log. A swapped file, a TEST root, a chain or a bundle fails.
#
# Quiet on success — one summary line.
#
# Usage: scripts/trust-anchor-check.sh [file]

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
anchor="${1:-${FLEET_ROOT_CERT:-$ROOT_DIR/certs/fleet-root-r1.crt}}"
expected="34:A1:3C:D1:7E:FC:6B:B8:BB:B3:11:3E:5D:88:7F:D2:AC:ED:3E:C6:F1:66:0C:B9:64:49:FF:89:37:73:D0:50"

fail() {
    printf 'trust-anchor: %s\n' "$1" >&2
    exit 1
}

command -v openssl >/dev/null 2>&1 || fail "openssl not found"
[ -f "$anchor" ] || fail "$anchor is missing"

# `openssl x509` reads only the first block, so a second one must be refused here.
blocks="$(grep -c -- '-----BEGIN ' "$anchor" || true)"
[ "$blocks" = "1" ] || fail "$anchor holds $blocks PEM blocks, expected exactly one certificate"

actual="$(openssl x509 -in "$anchor" -noout -fingerprint -sha256 2>/dev/null | sed 's/^.*=//')" \
    || fail "$anchor is not a readable certificate"
[ "$actual" = "$expected" ] || fail "$anchor is not the fleet root R1 (SHA-256 fingerprint $actual)"

# The firmware refuses anything around the one block (text, a second NUL, non-ASCII), and
# the fingerprint does not cover that, so the file must be the canonical PEM byte for byte.
openssl x509 -in "$anchor" 2>/dev/null | cmp -s - "$anchor" \
    || fail "$anchor holds more than the canonical PEM of the certificate"

printf 'trust-anchor: fleet root R1, SHA-256 %s\n' "$actual"
