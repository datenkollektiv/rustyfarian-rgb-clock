#!/usr/bin/env bash
set -euo pipefail
# write-partition-table.sh — write partitions.csv to the board's partition table at
# 0x8000 over USB, so a board flashed before portal_psk existed can take a PSK record.
#
# Usage: scripts/write-partition-table.sh
#
# Touches the 0x8000 sector only. NVS, both app slots and otadata stay as they are, so
# the clock keeps its Wi-Fi and MQTT provisioning. Before writing, the table read from
# the board must equal partitions.csv in every row except portal_psk (the pre-portal_psk
# five-row layout, or one with portal_psk elsewhere), flags included; any other geometry
# or flag is refused. After writing, the sector is read back and
# compared byte for byte. A table that already matches partitions.csv is left alone.
# The serial port is pinned for the run, and the board's MAC is checked again right
# before the write, so the table checked and the table written belong to one board.
#
# DRY_RUN=1 converts partitions.csv locally and prints the device commands, but reads
# nothing from the board and writes nothing.

umask 077
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
cd "$ROOT_DIR"

die() { printf 'Error: %s\n' "$*" >&2; exit 1; }

dry_run="${DRY_RUN:-0}"
export ESPFLASH_SKIP_UPDATE_CHECK=true

"$SCRIPT_DIR/check-partitions.sh" partitions.csv >/dev/null \
    || die "partitions.csv is not valid; nothing was written"

# run <cmd...>: execute, or under DRY_RUN print the exact command instead.
run() {
    if [ "$dry_run" = "1" ]; then
        printf '[dry-run] would run:'
        printf ' %q' "$@"
        printf '\n'
    else
        "$@"
    fi
}

mkdir -p "$ROOT_DIR/tmp"
find "$ROOT_DIR/tmp" -maxdepth 1 -type d -name 'partition-table.*' -mmin +60 -exec rm -rf {} + 2>/dev/null || true
work="$(mktemp -d "$ROOT_DIR/tmp/partition-table.XXXXXX")"
trap 'rm -rf "$work"' EXIT

espflash partition-table --to-binary -o "$work/new.bin" partitions.csv >&2 \
    || die "espflash could not convert partitions.csv to a binary table"

if [ "$dry_run" = "1" ]; then
    printf '[dry-run] would read 0x8000 (0xc00 bytes) and refuse unless it equals partitions.csv apart from the portal_psk row\n'
    run "$SCRIPT_DIR/espflash.sh" --require-port write-bin 0x8000 "$work/new.bin"
    run "$SCRIPT_DIR/espflash.sh" --require-port read-flash 0x8000 0xc00 "$work/readback.bin"
    printf '[dry-run] nothing was read from or written to the board\n'
    exit 0
fi

# shellcheck source=./lib.sh
. "$SCRIPT_DIR/lib.sh"

# One port and one board for the whole run: the table checked below must belong to the
# board that is written, so the MAC is checked again before the write.
pin_board \
    || die "could not pin one board (espflash board-info failed or no unique port); nothing was written"

"$SCRIPT_DIR/espflash.sh" --require-port read-flash 0x8000 0xc00 "$work/old.bin" >&2 \
    || die "could not read the partition table at 0x8000; nothing was written"
espflash partition-table --to-csv -o "$work/old.csv" "$work/old.bin" >/dev/null 2>&1 \
    || die "the table at 0x8000 is not a partition table; refusing to write over it"

# rows <csv>: "name type subtype offset size flags" per row, offset and size in decimal,
# flags sorted and colon-joined ("-" for none), without the portal_psk row. The board's
# table may differ from partitions.csv in that row only; a flag such as `encrypted` or
# `readonly` counts as a difference, because writing would silently change it.
rows() {
    local line name ptype psub off size flags
    while IFS= read -r line || [ -n "$line" ]; do
        line="${line%%#*}"
        [ -n "${line//[[:space:],]/}" ] || continue
        IFS=',' read -r name ptype psub off size flags <<< "$line"
        name="${name//[[:space:]]/}"; ptype="${ptype//[[:space:]]/}"; psub="${psub//[[:space:]]/}"
        off="${off//[[:space:]]/}"; size="${size//[[:space:]]/}"
        flags="${flags//[[:space:],]/}"
        flags="$(tr ':' '\n' <<< "$flags" | sed '/^$/d' | LC_ALL=C sort | paste -sd: -)"
        [ "$name" != portal_psk ] || continue
        printf '%s %s %s %d %d %s\n' "$name" "$ptype" "$psub" "$((off))" "$((size))" "${flags:--}"
    done < "$1"
}
rows "$work/old.csv" > "$work/old.rows" 2>/dev/null \
    || die "the board's partition table has rows this script cannot read; refusing to write"
rows partitions.csv > "$work/new.rows"
if ! cmp -s "$work/old.rows" "$work/new.rows"; then
    die "the board's table differs from partitions.csv in more than the portal_psk row (nvs, otadata, phy_init or an app slot has other geometry or flags); refusing to write"
fi

# The portal_psk row is the one row this script may change: it adds a missing row, or
# moves a misplaced one to the partitions.csv offset. A move does not copy the record, so
# the operator writes a fresh PSK afterwards.
psk_at() {
    awk -F, '{ n = $1; gsub(/[[:space:]]/, "", n); if (n == "portal_psk") { o = $4; gsub(/[[:space:]]/, "", o); print o; exit } }' "$1"
}
old_psk="$(psk_at "$work/old.csv")"
new_psk="$(psk_at partitions.csv)"
psk_note=""
if [ -z "$old_psk" ]; then
    psk_note="portal_psk is added at $new_psk; run just write-portal-psk next."
elif [ "$((old_psk))" -ne "$((new_psk))" ]; then
    psk_note="portal_psk moves from $old_psk to $new_psk; the record at $old_psk is not copied, so run just write-portal-psk next."
fi

if cmp -s "$work/old.bin" "$work/new.bin"; then
    printf "The board's partition table already matches partitions.csv; nothing was written.\n"
    exit 0
fi

same_board \
    || die "the board on $ESPFLASH_PORT is no longer the one whose table was checked ($PINNED_MAC); nothing was written"
"$SCRIPT_DIR/espflash.sh" --require-port write-bin 0x8000 "$work/new.bin" >&2 \
    || die "espflash write-bin failed at 0x8000"
"$SCRIPT_DIR/espflash.sh" --require-port read-flash 0x8000 0xc00 "$work/readback.bin" >&2 \
    || die "could not read the partition table back from 0x8000"
cmp -s "$work/new.bin" "$work/readback.bin" \
    || die "the partition table read back from 0x8000 differs from partitions.csv"

printf 'Partition table written at 0x8000 and read back; NVS and the app slots were not touched.\n'
if [ -n "$psk_note" ]; then printf '%s\n' "$psk_note"; fi
