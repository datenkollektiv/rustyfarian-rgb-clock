#!/usr/bin/env bash
set -euo pipefail
# hal-flash-tests.sh — hardware-free regression tests for the esp-hal fleet flash paths.
#
# scripts/flash-hal.sh --ota-table (`just flash-hal-fleet`) and scripts/save-image-hal.sh
# (`just save-image-hal-fleet`, `bench-flash-hal-fleet`) put the fleet image on a board that
# is then updated over DDI. Both must refuse a bootloader that cannot roll back a failed
# update: none at all (espflash's bundled one), or an IDF build whose generated sdkconfig
# lacks CONFIG_BOOTLOADER_APP_ROLLBACK_ENABLE=y. The default esp-hal image (no option) keeps
# its fallback. A fake `espflash` on PATH records `flash` and `save-image` instead of running
# them, a fake IDF tree holds the bootloader, and CHECK_IMAGE_BIN skips the size check.
#
# Quiet on success — one summary line, since this runs on every `just verify`.
# Pass -v (or set VERBOSE=1) to list each case.
#
# Usage: scripts/hal-flash-tests.sh [-v]

verbose="${VERBOSE:-0}"
if [ "${1:-}" = "-v" ]; then
    verbose=1
fi

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
FLASH="$SCRIPT_DIR/flash-hal.sh"
SAVE="$SCRIPT_DIR/save-image-hal.sh"

work="$ROOT_DIR/tmp/hal-flash-tests"
rm -rf "$work"
mkdir -p "$work/bin" "$work/dev"

cat > "$work/bin/espflash" <<'EOF'
#!/usr/bin/env bash
case "${1:-}" in
    flash)
        printf 'FAKE-FLASH %s\n' "$*" >> "$FAKE_LOG"
        ;;
    save-image)
        printf 'FAKE-SAVE %s\n' "$*" >> "$FAKE_LOG"
        # The image is the last argument.
        printf 'image' > "${!#}"
        ;;
    *)
        printf 'fake espflash: unexpected subcommand %s\n' "$*" >&2
        exit 99
        ;;
esac
EOF
chmod +x "$work/bin/espflash"

hal_dir="$work/hal"
idf_dir="$work/idf"
mkdir -p "$hal_dir/riscv32imc-unknown-none-elf/release"
: > "$hal_dir/riscv32imc-unknown-none-elf/release/rustyfarian-esp-hal-rgb-clock"
app_bin="$work/app.bin"
printf 'app' > "$app_bin"
out_dir="$idf_dir/riscv32imc-esp-espidf/release/build/esp-idf-sys-fake/out"
bl="$out_dir/build/bootloader/bootloader.bin"
image="$work/out/image.bin"
log="$work/espflash.log"

# stage_idf <none|rollback|no-rollback|not-set|no-sdkconfig|two>
stage_idf() {
    rm -rf "$idf_dir"
    [ "$1" = "none" ] && return 0
    mkdir -p "$(dirname "$bl")"
    : > "$bl"
    case "$1" in
        rollback) printf 'CONFIG_FOO=y\nCONFIG_BOOTLOADER_APP_ROLLBACK_ENABLE=y\n' > "$out_dir/sdkconfig" ;;
        no-rollback) printf 'CONFIG_FOO=y\n' > "$out_dir/sdkconfig" ;;
        not-set) printf '# CONFIG_BOOTLOADER_APP_ROLLBACK_ENABLE is not set\n' > "$out_dir/sdkconfig" ;;
        no-sdkconfig) ;;
        two)
            printf 'CONFIG_BOOTLOADER_APP_ROLLBACK_ENABLE=y\n' > "$out_dir/sdkconfig"
            mkdir -p "$idf_dir/riscv32imc-esp-espidf/release/build/esp-idf-sys-stale/out/build/bootloader"
            : > "$idf_dir/riscv32imc-esp-espidf/release/build/esp-idf-sys-stale/out/build/bootloader/bootloader.bin"
            ;;
    esac
}

failures=0
total=0

# run_case <name> <idf state> <expected status> <output must contain> <log must contain|-> <image: yes|no|-> -- <command...>
# The log needle is "-" when no fake espflash call may happen.
run_case() {
    local name="$1" idf_state="$2" want_status="$3" needle="$4" log_needle="$5" want_image="$6"
    shift 7
    total=$((total + 1))
    stage_idf "$idf_state"
    : > "$log"
    rm -rf "$work/out"
    mkdir -p "$work/out"
    set +e
    output="$(env -u ESPFLASH_PORT PATH="$work/bin:$PATH" FAKE_LOG="$log" CHECK_IMAGE_BIN="$app_bin" \
        DETECT_PORT_DEV_DIR="$work/dev" "$@" 2>&1)"
    status=$?
    set -e
    local ok=yes
    if [ "$status" -ne "$want_status" ]; then ok=no; fi
    case "$output" in *"$needle"*) ;; *) ok=no ;; esac
    if [ "$log_needle" = "-" ]; then
        if [ -s "$log" ]; then ok=no; fi
    else
        case "$(cat "$log")" in *"$log_needle"*) ;; *) ok=no ;; esac
    fi
    if [ "$want_image" = "yes" ] && [ ! -s "$image" ]; then ok=no; fi
    if [ "$want_image" = "no" ] && [ -e "$image" ]; then ok=no; fi
    if [ "$ok" = "yes" ]; then
        if [ "$verbose" = "1" ]; then printf 'ok       %s\n' "$name"; fi
    else
        failures=$((failures + 1))
        printf 'FAIL     %s — exit %d (wanted %d)\n' "$name" "$status" "$want_status" >&2
        printf '           wanted output substring: %s\n' "$needle" >&2
        printf '           wanted log substring: %s\n' "$log_needle" >&2
        printf '%s\n' "$output" | sed 's/^/           /' >&2
        printf '           log: %s\n' "$(cat "$log")" >&2
    fi
}

# --- flash-hal.sh --ota-table (just flash-hal-fleet) -------------------------
run_case "fleet flash with a rollback bootloader writes it, the OTA table and the app" rollback \
    0 "rollback enabled" "--bootloader $bl --partition-table" - -- \
    "$FLASH" c3 "$hal_dir" "$idf_dir" --ota-table
run_case "fleet flash without an IDF bootloader is refused, no bundled fallback" none \
    1 "needs one with rollback" - - -- \
    "$FLASH" c3 "$hal_dir" "$idf_dir" --ota-table
run_case "fleet flash with a bootloader built without rollback is refused, remedy cleans first" no-rollback \
    1 "just clean-idf && just build idf_c3_rgb_clock" - - -- \
    "$FLASH" c3 "$hal_dir" "$idf_dir" --ota-table
run_case "fleet flash with rollback 'is not set' is refused" not-set \
    1 "WITHOUT rollback" - - -- \
    "$FLASH" c3 "$hal_dir" "$idf_dir" --ota-table
run_case "fleet flash without a generated sdkconfig is refused" no-sdkconfig \
    1 "no generated sdkconfig" - - -- \
    "$FLASH" c3 "$hal_dir" "$idf_dir" --ota-table
run_case "fleet flash with two IDF bootloaders is refused rather than one chosen" two \
    1 "multiple IDF-built bootloaders" - - -- \
    "$FLASH" c3 "$hal_dir" "$idf_dir" --ota-table

# --- flash-hal.sh without an option (default image, no OTA) ------------------
run_case "default flash without an IDF bootloader still falls back to the bundled one" none \
    0 "espflash uses its bundled one" "FAKE-FLASH flash --chip esp32c3" - -- \
    "$FLASH" c3 "$hal_dir" "$idf_dir"

# --- save-image-hal.sh (just save-image-hal-fleet, bench-flash-hal-fleet) ----
run_case "fleet save with a rollback bootloader writes the merged image" rollback \
    0 "Merged image" "--bootloader $bl --partition-table" yes -- \
    "$SAVE" c3 "$hal_dir" "$idf_dir" "$image"
run_case "fleet save with a bootloader built without rollback is refused, no image" no-rollback \
    1 "WITHOUT rollback" - no -- \
    "$SAVE" c3 "$hal_dir" "$idf_dir" "$image"
run_case "fleet save without a generated sdkconfig is refused, no image" no-sdkconfig \
    1 "no generated sdkconfig" - no -- \
    "$SAVE" c3 "$hal_dir" "$idf_dir" "$image"
run_case "fleet save with two IDF bootloaders is refused, no image" two \
    1 "multiple IDF-built bootloaders" - no -- \
    "$SAVE" c3 "$hal_dir" "$idf_dir" "$image"
run_case "fleet save without an IDF bootloader is refused, no image" none \
    1 "no IDF-built c3 bootloader" - no -- \
    "$SAVE" c3 "$hal_dir" "$idf_dir" "$image"

if [ "$failures" -ne 0 ]; then
    printf 'hal-flash-tests: %d of %d cases failed\n' "$failures" "$total" >&2
    exit 1
fi
printf 'hal-flash-tests: %d cases passed\n' "$total"
