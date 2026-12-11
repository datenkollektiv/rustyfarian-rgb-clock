#!/usr/bin/env bash
set -euo pipefail
# preflight.sh — build the firmware and validate everything a flash depends on,
# without touching the device. Prints the resolved bootloader path on stdout; all
# progress and diagnostics go to stderr, so callers can capture just the path.
#
# Usage: scripts/preflight.sh <idf_{chip}_{name}>   e.g. idf_c6_rgb_clock
#   FIRMWARE_FEATURES=<cargo features> builds a feature image, e.g. `ddi-lab`
#   (`just flash-lab`); unset builds the default image.
#
# This exists so `just flash-baseline` can build and validate BEFORE erasing the
# chip. A compile error, a missing or ambiguous bootloader, or a bootloader built
# without rollback must never leave a working device wiped of its credentials.

# Not `${1:?...}`: a `}` inside the message (from `{chip}`) closes the parameter
# expansion early, so the usage text leaks into the variable's value.
example="${1:-}"
if [ -z "$example" ]; then
    printf 'Usage: %s <idf_{chip}_{name}>  e.g. idf_c6_rgb_clock\n' "$0" >&2
    exit 2
fi
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=./lib.sh
. "$SCRIPT_DIR/lib.sh"
chip_env="$("$SCRIPT_DIR/chip-env.sh" "$example" --idf-only)" || exit 1
eval "$chip_env"

target_dir="${CARGO_TARGET_DIR:-target}"

# Validate the table's geometry here, in the script path, so `just flash` cannot
# skip it: only `just flash-baseline` declares the recipe dependency, and espflash
# itself checks neither the type/subtype pairs nor NVS stability.
"$SCRIPT_DIR/check-partitions.sh" >&2

printf 'Building %s (MCU=%s, target=%s)...\n' "$example" "$MCU" "$TARGET" >&2
features="${FIRMWARE_FEATURES:-}"
MCU="$MCU" cargo build --release --target "$TARGET" ${features:+--features "$features"} >&2

app="$target_dir/$TARGET/release/rustyfarian-rgb-clock"
if [ ! -f "$app" ]; then
    printf 'Error: app binary not found at %s\n' "$app" >&2
    exit 1
fi

# Measure the real flashable image against both OTA slots. partition-check's size
# constant is only a historical floor; this is the check that tracks growth.
"$SCRIPT_DIR/check-image-size.sh" "$example" "$app" >&2

# A multiple-candidates error exits inside the command substitution; the `if` keeps
# that from being swallowed by `set -e` without a second, redundant message.
if ! bl="$(find_idf_bootloader "$TARGET" "$target_dir")"; then
    exit 1
fi
if [ -z "$bl" ]; then
    printf 'Error: no esp-idf-sys-built bootloader under %s.\n' "$target_dir" >&2
    printf 'Run `just clean-idf && just build`; flashing espflash-bundled v5.5.1 would disable rollback.\n' >&2
    exit 1
fi

# Rollback must be compiled into THIS bootloader (its generated sdkconfig, see lib.sh);
# a cached build predating the setting still lets mark_valid() report success while
# rollback is inert, which is the failure this guard exists to prevent.
check_bootloader_rollback "$bl" 'just clean-idf && just build' || exit 1

printf 'Preflight OK — app: %s\n' "$app" >&2
printf 'Preflight OK — bootloader (rollback enabled): %s\n' "$bl" >&2
printf '%s\n' "$bl"
