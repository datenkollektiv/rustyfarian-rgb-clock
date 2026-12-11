#!/usr/bin/env bash
# lib.sh — shared helper functions for scripts/
# Source this file; do not execute it directly.

if [ "${BASH_SOURCE[0]}" = "$0" ]; then
    printf 'Error: lib.sh must be sourced, not executed directly.\n' >&2
    exit 2
fi

# is_ramdisk_mounted <path>
# Returns 0 if <path> is a live mounted volume on macOS, 1 otherwise.
# Uses `diskutil info` rather than parsing `mount`, so a stale /Volumes/<name>
# directory (left over from a failed detach) is correctly reported as unmounted.
is_ramdisk_mounted() {
    local path="$1"
    [ -n "$path" ] || return 1
    diskutil info "$path" >/dev/null 2>&1
}

# find_idf_bootloader <target-triple> [target-dir]
# Prints the path to the bootloader esp-idf-sys built for <target-triple>.
# Prints nothing (status 0) when no bootloader has been built yet.
# Prints a diagnostic and exits 1 when several candidates exist, because picking
# one arbitrarily can flash a bootloader built from a stale sdkconfig.
find_idf_bootloader() {
    local idf_target="$1"
    local idf_dir="${2:-target}"
    local resolved
    if [[ "$idf_dir" = /* ]]; then
        resolved="$idf_dir"
    else
        resolved="$PWD/$idf_dir"
    fi
    # nullglob so a non-match yields an empty array rather than the literal pattern.
    shopt -s nullglob
    local candidates=( "$resolved/$idf_target/release/build"/esp-idf-sys-*/out/build/bootloader/bootloader.bin )
    shopt -u nullglob
    if [ ${#candidates[@]} -gt 1 ]; then
        printf 'Error: multiple IDF-built bootloaders for target "%s":\n' "$idf_target" >&2
        printf '  %s\n' "${candidates[@]}" >&2
        printf 'Run `just clean-idf` and rebuild so exactly one remains.\n' >&2
        exit 1
    fi
    if [ ${#candidates[@]} -eq 1 ]; then
        printf '%s\n' "${candidates[0]}"
    fi
}

# check_bootloader_rollback <bootloader.bin> <remedy>
# Returns 0 when the sdkconfig esp-idf-sys generated beside <bootloader.bin> enables
# CONFIG_BOOTLOADER_APP_ROLLBACK_ENABLE=y; otherwise prints why, then "Run `<remedy>`",
# and returns 1. The bootloader sits at <out>/build/bootloader/bootloader.bin and its
# sdkconfig at <out>/sdkconfig. Checking that generated file — not sdkconfig.defaults —
# is what proves rollback is compiled into THIS bootloader: a cached build predating the
# setting still lets mark_valid() report success while rollback is inert.
check_bootloader_rollback() {
    local bl="$1" remedy="$2"
    local sdkconfig="${bl%/build/bootloader/bootloader.bin}/sdkconfig"
    if [ ! -f "$sdkconfig" ]; then
        printf 'Error: no generated sdkconfig beside the bootloader (looked for %s).\n' "$sdkconfig" >&2
        printf 'Run `%s` to regenerate the ESP-IDF build tree.\n' "$remedy" >&2
        return 1
    fi
    if ! grep -qx 'CONFIG_BOOTLOADER_APP_ROLLBACK_ENABLE=y' "$sdkconfig"; then
        printf 'Error: the selected bootloader was built WITHOUT rollback enabled.\n' >&2
        printf '  bootloader: %s\n' "$bl" >&2
        printf '  sdkconfig:  %s\n' "$sdkconfig" >&2
        printf 'OTA rollback would be silently inert — mark_valid() would still succeed.\n' >&2
        printf 'Run `%s`, then retry.\n' "$remedy" >&2
        return 1
    fi
}

LIB_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

# board_mac
# Prints the MAC that `espflash board-info` reports on the port scripts/espflash.sh picks.
board_mac() {
    "$LIB_DIR/espflash.sh" --require-port board-info | sed -n 's/^MAC address:[[:space:]]*//p'
}

# pin_board
# Resolves the serial port once and exports it as ESPFLASH_PORT, so every later
# scripts/espflash.sh call in this run reaches the same port instead of detecting again,
# and records the board's MAC in PINNED_MAC. Returns 1 without a unique port or a MAC.
pin_board() {
    local port
    port="$("$LIB_DIR/detect-port.sh")"
    if [ -z "$port" ]; then
        printf 'Error: no unique serial port detected; set ESPFLASH_PORT or detach the other boards.\n' >&2
        return 1
    fi
    export ESPFLASH_PORT="$port"
    PINNED_MAC="$(board_mac)" || return 1
    [ -n "$PINNED_MAC" ]
}

# same_board
# Returns 0 when the pinned port still answers with PINNED_MAC, so a board swapped
# mid-run is caught before anything is written to it.
same_board() {
    local now
    now="$(board_mac)" || return 1
    [ -n "$now" ] && [ "$now" = "${PINNED_MAC:-}" ]
}
