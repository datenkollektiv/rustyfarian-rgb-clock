#!/usr/bin/env bash
set -euo pipefail
# esp-clang.sh — the C toolchain of the esp-hal fleet image: mbedtls-rs-sys compiles Mbed TLS from source with CMake and a clang
# Usage: scripts/esp-clang.sh <path|cmake>
#   path     print the clang that builds Mbed TLS and exit 0; exit 1 with a hint when none is usable
#   cmake    check CMake >= 3.19 and make, print their versions and exit 0
#
# A usable clang lists the riscv32 and xtensa back ends in `--print-targets`. Apple clang lists neither, and the
# build then fails inside CMake, so the `*-hal-fleet` recipes export CLANG_PATH from `path`. Espressif's esp-clang, the
# one ESP-IDF v6.1 installs, has both. The recipes export CLANG_PATH only for their own run: bindgen in the ESP-IDF
# builds reads it too, so it must never be set globally.
# ESP_CLANG_INSTALL_DIR overrides the install root (default ~/.espressif/tools/esp-clang), e.g. for a CI cache.

# The release tag ESP-IDF v6.1 installs, so one copy serves both builds.
ESP_CLANG_TAG="esp-21.1.3_20260408"
CMAKE_MIN="3.19"
root="${ESP_CLANG_INSTALL_DIR:-$HOME/.espressif/tools/esp-clang}"

die() {
    printf 'Error: %s\n' "$*" >&2
    exit 1
}

# clang_usable <clang>: an executable clang whose --print-targets lists both the riscv32 and the xtensa back end
clang_usable() {
    local targets
    [ -x "$1" ] || return 1
    targets="$("$1" --print-targets 2>/dev/null)" || return 1
    grep -Eq '^[[:space:]]*riscv32[[:space:]]' <<< "$targets" && grep -Eq '^[[:space:]]*xtensa[[:space:]]' <<< "$targets"
}

# find_clang: print the first usable clang and return 0; return 1 when there is none.
# CLANG_PATH, when set, is the only candidate (an explicit choice is never silently replaced).
find_clang() {
    if [ -n "${CLANG_PATH:-}" ]; then
        clang_usable "$CLANG_PATH" || return 1
        printf '%s\n' "$CLANG_PATH"
        return 0
    fi
    local c
    shopt -s nullglob
    local espup=("$HOME"/.rustup/toolchains/esp/xtensa-esp32-elf-clang/*/esp-clang/bin/clang)
    local others=("$root"/*/esp-clang/bin/clang)
    shopt -u nullglob
    while IFS= read -r c; do
        [ -n "$c" ] || continue
        if clang_usable "$c"; then
            printf '%s\n' "$c"
            return 0
        fi
    done < <(
        printf '%s\n' "$root/$ESP_CLANG_TAG/esp-clang/bin/clang"
        printf '%s\n' ${espup[@]+"${espup[@]}"}
        printf '%s\n' ${others[@]+"${others[@]}"} | sort -rV
    )
    return 1
}

cmd_path() {
    local found
    if found="$(find_clang)"; then
        printf '%s\n' "$found"
    elif [ -n "${CLANG_PATH:-}" ]; then
        die "CLANG_PATH=$CLANG_PATH is not a clang with riscv32 and xtensa back ends; unset it or point it at an esp-clang"
    else
        die "no esp-clang with riscv32 and xtensa back ends found under $root; run just setup idf or a first ESP-IDF build (ESP-IDF v6.1 tooling installs it there), or set CLANG_PATH to one"
    fi
}

cmd_cmake() {
    local v
    command -v cmake >/dev/null 2>&1 || die "cmake not found (need $CMAKE_MIN or newer); install: brew install cmake (macOS) or sudo apt-get install cmake (Linux)"
    v="$(cmake --version | sed -n 's/^cmake version //p' | head -1)"
    [ "$(printf '%s\n' "$CMAKE_MIN" "$v" | sort -V | head -1)" = "$CMAKE_MIN" ] || die "cmake $v is older than $CMAKE_MIN; install a newer cmake (brew upgrade cmake, or a newer apt package)"
    command -v make >/dev/null 2>&1 || die "make not found; install: xcode-select --install (macOS) or sudo apt-get install make (Linux)"
    printf 'cmake %s, make found\n' "$v"
}

usage() {
    printf 'Usage: %s <path|cmake>\n' "$0" >&2
}

main() {
    case "${1:-}" in
        path) cmd_path ;;
        cmake) cmd_cmake ;;
        *) usage; exit 2 ;;
    esac
}

# Sourced by the checks below to reach the helpers; executed by the justfile.
if [ "${BASH_SOURCE[0]}" = "$0" ]; then
    main "$@"
fi
