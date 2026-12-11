#!/usr/bin/env bash
# save-image-hal.sh — save the bare-metal fleet image for a chip as a merged whole-flash image.
# Usage: save-image-hal.sh <chip> <hal-target-dir> <idf-target-dir> <image>
# The remote bench takes merged images only (bootloader at 0x0, table at 0x8000). This writes
# the same layout as `flash-hal.sh --ota-table`: the IDF-built bootloader, partitions.csv and
# the app in ota_0. It stops without an IDF-built bootloader, because espflash's bundled one
# may not boot these boards, and on one built without rollback (lib.sh
# check_bootloader_rollback), which could not roll back a failed DDI update.
# The image ends with the app, so it never reaches the portal PSK
# sector, and it holds no password or token. Touches no board.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=./lib.sh
. "$SCRIPT_DIR/lib.sh"

if [ $# -ne 4 ]; then
    printf 'Usage: %s <chip> <hal-target-dir> <idf-target-dir> <image>\n' "$0" >&2
    exit 2
fi
chip="$1"
hal_dir="$2"
idf_dir="$3"
image="$4"
chip_env="$("$SCRIPT_DIR/hal-chip-env.sh" "$chip")"
eval "$chip_env"
elf="$hal_dir/$HAL_TARGET/release/rustyfarian-esp-hal-rgb-clock"
[ -f "$elf" ] || { printf 'Error: no release ELF at %s; run just build-hal-fleet %s first.\n' "$elf" "$chip" >&2; exit 1; }

"$SCRIPT_DIR/check-hal-image-size.sh" "$chip" "$hal_dir"

bl="$(find_idf_bootloader "$IDF_TARGET" "$idf_dir")"
if [ -z "$bl" ]; then
    printf 'Error: no IDF-built %s bootloader found; run `just build idf_%s_rgb_clock` once.\n' "$chip" "$chip" >&2
    exit 1
fi
check_bootloader_rollback "$bl" "just clean-idf && just build idf_${chip}_rgb_clock" || exit 1
printf 'Using IDF bootloader (rollback enabled) %s\n' "$bl"

mkdir -p "$(dirname "$image")"
rm -f "$image"
espflash save-image --chip "$ESPFLASH_CHIP" --merge --skip-padding --ignore-app-descriptor --flash-size 4mb \
    --bootloader "$bl" --partition-table "$SCRIPT_DIR/../partitions.csv" "$elf" "$image"
[ -f "$image" ] || { printf 'Error: espflash save-image produced no file at %s\n' "$image" >&2; exit 1; }
printf 'Merged image: %s (%s bytes, sha256 %s)\n' "$image" "$(wc -c < "$image" | tr -d ' ')" "$(shasum -a 256 "$image" | awk '{ print $1 }')"
