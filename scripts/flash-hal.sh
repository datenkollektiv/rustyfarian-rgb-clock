#!/usr/bin/env bash
# flash-hal.sh — flash the bare-metal esp-hal image for a chip; `--monitor` also opens the monitor.
# Usage: flash-hal.sh <chip> <hal-target-dir> [idf-target-dir] [--monitor|--ota-table]
# Reuses the IDF-built bootloader of the pinned ESP-IDF when one exists; otherwise espflash falls
# back to its bundled bootloader. Uses espflash's default partition table (app at
# 0x10000), not partitions.csv: the default hal image has no OTA.
# `--ota-table` is for the fleet image, whose DDI runtime needs two OTA slots: it writes
# partitions.csv, puts the app into ota_0 and erases otadata, so the bootloader starts ota_0.
# It also requires the IDF-built bootloader with rollback compiled in (lib.sh
# check_bootloader_rollback), as the ESP-IDF flash path does: espflash's bundled bootloader
# cannot roll back a DDI update that fails its health check.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=./lib.sh
. "$SCRIPT_DIR/lib.sh"

if [ $# -lt 2 ]; then
    printf 'Usage: %s <chip> <hal-target-dir> [idf-target-dir] [--monitor|--ota-table]\n' "$0" >&2
    exit 2
fi
chip="$1"
hal_dir="$2"
idf_dir="${3:-target}"
# `just run-hal` forwards --monitor; `just flash-hal` flashes only.
monitor_args=()
table_args=()
case "${4:-}" in
    "") ;;
    --monitor) monitor_args=(--monitor) ;;
    --ota-table) table_args=(--partition-table "$SCRIPT_DIR/../partitions.csv" --erase-parts otadata) ;;
    *) printf 'Error: unknown option %s (expected --monitor or --ota-table)\n' "$4" >&2; exit 2 ;;
esac
chip_env="$("$SCRIPT_DIR/hal-chip-env.sh" "$chip")"
eval "$chip_env"
elf="$hal_dir/$HAL_TARGET/release/rustyfarian-esp-hal-rgb-clock"

# The default table's app spans the portal PSK sector; refuse an image that would reach it.
"$SCRIPT_DIR/check-hal-image-size.sh" "$chip" "$hal_dir"

bootloader_args=()
bl="$(find_idf_bootloader "$IDF_TARGET" "$idf_dir")"
if [ ${#table_args[@]} -gt 0 ]; then
    # The fleet image is updated over DDI: no fallback to a bootloader without rollback.
    if [ -z "$bl" ]; then
        printf 'Error: no IDF-built %s bootloader found; the fleet image needs one with rollback. Run `just build idf_%s_rgb_clock` once.\n' "$chip" "$chip" >&2
        exit 1
    fi
    check_bootloader_rollback "$bl" "just clean-idf && just build idf_${chip}_rgb_clock" || exit 1
    printf 'Using IDF bootloader (rollback enabled) %s\n' "$bl"
    bootloader_args=(--bootloader "$bl")
elif [ -n "$bl" ]; then
    printf 'Using IDF bootloader %s\n' "$bl"
    bootloader_args=(--bootloader "$bl")
else
    printf 'Warning: no IDF %s bootloader found; espflash uses its bundled one.\n' "$chip" >&2
    printf '(optional: `just build idf_%s_rgb_clock` to reuse the IDF-built bootloader)\n' "$chip" >&2
fi

port="$("$SCRIPT_DIR/detect-port.sh")"
port_args=()
if [ -n "$port" ]; then
    port_args=(--port "$port")
fi

exec espflash flash --chip "$ESPFLASH_CHIP" --ignore-app-descriptor --flash-size 4mb \
    ${bootloader_args[@]+"${bootloader_args[@]}"} \
    ${table_args[@]+"${table_args[@]}"} \
    ${port_args[@]+"${port_args[@]}"} \
    ${monitor_args[@]+"${monitor_args[@]}"} \
    "$elf"
