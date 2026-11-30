#!/usr/bin/env bash
set -euo pipefail
# check-hal-image-size.sh — check that the esp-hal app image ends before the portal PSK.
#
# Usage: scripts/check-hal-image-size.sh <chip> [hal-target-dir]
#   CHECK_IMAGE_BIN=<file> measures that app image instead of generating one from the ELF
#   (scripts/portal-psk-tests.sh uses it).
#
# The esp-hal tier flashes with espflash's default partition table, whose app starts at
# 0x10000 and spans the PSK sector, so nothing in the table keeps a large image off the
# portal_psk sector at the offset partitions.csv pins (0x3a0000). This script generates
# the app image espflash writes and refuses one that would reach that sector, because the
# write would erase the PSK and a later PSK write would corrupt the image.
# scripts/flash-hal.sh runs it before every flash; `just image-check-hal` runs it alone.

chip="${1:-}"
if [ -z "$chip" ]; then
    printf 'Usage: %s <chip> [hal-target-dir]\n' "$0" >&2
    exit 2
fi
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
hal_dir="${2:-$ROOT_DIR/target/hal}"

# espflash's default partition table puts the app at 0x10000 (scripts/flash-hal.sh).
app_offset=$((0x10000))
psk="$(awk -F, '{ n = $1; gsub(/[[:space:]]/, "", n); if (n == "portal_psk") { o = $4; gsub(/[[:space:]]/, "", o); print o; exit } }' "$ROOT_DIR/partitions.csv")"
[ -n "$psk" ] || { printf 'Error: partitions.csv has no portal_psk row\n' >&2; exit 1; }
limit=$(( psk - app_offset ))

bin="${CHECK_IMAGE_BIN:-}"
if [ -n "$bin" ]; then
    [ -f "$bin" ] || { printf 'Error: CHECK_IMAGE_BIN=%s not found\n' "$bin" >&2; exit 1; }
else
    eval "$("$SCRIPT_DIR/hal-chip-env.sh" "$chip")"
    elf="$hal_dir/$HAL_TARGET/release/rustyfarian-esp-hal-rgb-clock"
    [ -f "$elf" ] || { printf 'Error: no release ELF at %s; run `just build-hal %s` first.\n' "$elf" "$chip" >&2; exit 1; }
    mkdir -p "$ROOT_DIR/tmp"
    bin="$ROOT_DIR/tmp/hal-${chip}-app.bin"
    rm -f "$bin"
    ESPFLASH_SKIP_UPDATE_CHECK=true espflash save-image --chip "$ESPFLASH_CHIP" --ignore-app-descriptor --flash-size 4mb "$elf" "$bin" >&2
    [ -f "$bin" ] || { printf 'Error: espflash save-image produced no file at %s\n' "$bin" >&2; exit 1; }
fi

size=$(wc -c < "$bin" | tr -d ' ')
end=$(( app_offset + size ))
if [ "$size" -gt "$limit" ]; then
    printf 'FAIL: the esp-hal %s image is %s bytes and would end at 0x%x, past portal_psk at %s (%s bytes too big)\n' \
        "$chip" "$size" "$end" "$psk" $(( size - limit )) >&2
    exit 1
fi
printf 'OK: the esp-hal %s image is %s bytes and ends at 0x%x, before portal_psk at %s (%d KiB headroom)\n' \
    "$chip" "$size" "$end" "$psk" $(( (limit - size) / 1024 )) >&2
