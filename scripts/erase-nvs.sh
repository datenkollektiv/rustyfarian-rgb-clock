#!/usr/bin/env bash
set -euo pipefail
# erase-nvs.sh — erase only the `nvs` partition of the attached board (`just erase-nvs`).
#
# Clears the stored provisioning record (Wi-Fi, MQTT, device name) and the OTA records, and
# keeps the portal PSK, the partition table, otadata and both app slots. The board then opens
# the portal on its next boot, so it can be provisioned again without `write-portal-psk`.
#
# The one-time upgrade step for an esp-hal board provisioned before network 0.10.0 (rgb-clock v0.4.0):
# network 0.10 refuses that old record at the `nvs` offset and the firmware never erases it.
#
# The `nvs` row is looked up by label in partitions.csv and must sit at 0x9000 with 0x6000
# bytes, where espflash's default table puts it too, so one erase fits a board on either
# table (the default esp-hal image is flashed with espflash's default table).
#
# Usage: scripts/erase-nvs.sh
#   DRY_RUN=1                print the espflash command and touch nothing
#   PARTITIONS_CSV=<file>    the partition table to read (tests only; default partitions.csv)
#   ESPFLASH_PORT=<port>     the port to use; an ambiguous port is refused

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
table="${PARTITIONS_CSV:-$ROOT_DIR/partitions.csv}"

# The offset and size columns of the `nvs` row, whitespace removed.
row="$(awk -F, '{ n = $1; gsub(/[[:space:]]/, "", n); if (n == "nvs") { o = $4; s = $5; gsub(/[[:space:]]/, "", o); gsub(/[[:space:]]/, "", s); print o " " s; exit } }' "$table")"
if [ -z "$row" ]; then
    printf 'Error: %s has no nvs row.\n' "$table" >&2
    exit 1
fi
read -r offset size <<< "$row"
# Plain numbers only before any arithmetic: `$((...))` would evaluate a name or an array
# subscript from the table, and a failed expansion inside `[ ]` reads as false, not as an error.
number='^(0x[0-9A-Fa-f]+|[0-9]+)$'
if ! [[ "$offset" =~ $number ]] || ! [[ "$size" =~ $number ]] \
    || [ "$((offset))" -ne $((0x9000)) ] || [ "$((size))" -ne $((0x6000)) ]; then
    printf 'Error: the nvs row of %s is at %s with %s bytes, not 0x9000 with 0x6000 (espflash'"'"'s default table);\n' "$table" "$offset" "$size" >&2
    printf 'one erase would no longer fit a board on either table. Refusing.\n' >&2
    exit 1
fi

cmd=(erase-parts --partition-table "$table" nvs)
if [ "${DRY_RUN:-}" = "1" ]; then
    printf 'DRY_RUN: espflash %s (the port is checked only in a real run)\n' "${cmd[*]}"
    exit 0
fi

"$SCRIPT_DIR/espflash.sh" --require-port "${cmd[@]}"
printf 'Erased nvs (0x9000, 0x6000); the portal PSK and the apps are kept.\n'
printf 'Next: reset the board, join the Rustyfarian-XXXX access point with its PSK, and provision again.\n'
