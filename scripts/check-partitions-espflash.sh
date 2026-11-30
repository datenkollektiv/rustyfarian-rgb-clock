#!/usr/bin/env bash
set -euo pipefail
# check-partitions-espflash.sh — round-trip partitions.csv through espflash's own
# partition-table converter and compare the rows that come back.
#
# scripts/check-partitions.sh checks the geometry against the rules this project
# depends on; this check asks the tool that writes the table to the device whether it
# reads the same rows back. A subtype espflash cannot encode (the `undefined` of
# portal_psk, which espflash 4.6.0 panics on for 0x40) fails here on the host, not
# during a flash.
#
# Only the numeric fields are compared (name, type, subtype, offset, size), so the
# hex-versus-decimal spelling of the offsets does not matter. The table is converted
# to binary and back; nothing is written to a device.
#
# Skips with a warning when espflash is not on PATH (`just setup idf` installs it).
#
# Usage: scripts/check-partitions-espflash.sh [path-to-csv]
#   default csv: partitions.csv

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CSV="${1:-partitions.csv}"

if ! command -v espflash >/dev/null 2>&1; then
    printf 'WARN: espflash is not on PATH, so partition-espflash-check was skipped (run `just setup idf`)\n' >&2
    exit 0
fi
[ -f "$CSV" ] || { printf 'FAIL: %s not found\n' "$CSV" >&2; exit 1; }

trim() { local s="$1"; s="${s#"${s%%[![:space:]]*}"}"; printf '%s' "${s%"${s##*[![:space:]]}"}"; }

# normalise <csv> — print "name type subtype offset size" per row, offsets and sizes in decimal.
normalise() {
    local line name ptype psub off size
    while IFS= read -r line || [ -n "$line" ]; do
        line="${line%%#*}"
        [ -n "${line//[[:space:],]/}" ] || continue
        IFS=',' read -r name ptype psub off size _ <<< "$line"
        name=$(trim "${name:-}"); ptype=$(trim "${ptype:-}"); psub=$(trim "${psub:-}")
        off=$(trim "${off:-}"); size=$(trim "${size:-}")
        if ! [[ "$off" =~ ^(0[xX][0-9a-fA-F]+|[0-9]+)$ && "$size" =~ ^(0[xX][0-9a-fA-F]+|[0-9]+)$ ]]; then
            printf 'FAIL: %s row "%s" has a non-numeric offset or size; this check compares decimal or 0x-hex fields only\n' "$1" "$name" >&2
            return 1
        fi
        printf '%s %s %s %d %d\n' "$name" "$ptype" "$psub" "$((off))" "$((size))"
    done < "$1"
}

mkdir -p "$ROOT_DIR/tmp"
work="$(mktemp -d "$ROOT_DIR/tmp/partition-espflash.XXXXXX")"
trap 'rm -rf "$work"' EXIT

export ESPFLASH_SKIP_UPDATE_CHECK=true
espflash partition-table --to-binary -o "$work/table.bin" "$CSV" >&2
espflash partition-table --to-csv -o "$work/roundtrip.csv" "$work/table.bin" >&2

normalise "$CSV" > "$work/source.rows"
normalise "$work/roundtrip.csv" > "$work/roundtrip.rows"

if ! diff -u "$work/source.rows" "$work/roundtrip.rows" >&2; then
    printf '\nFAIL: espflash does not read back the rows of %s as written.\n' "$CSV" >&2
    exit 1
fi

printf 'OK: %s round-trips through espflash partition-table (%d rows).\n' \
    "$CSV" "$(wc -l < "$work/source.rows" | tr -d ' ')"
