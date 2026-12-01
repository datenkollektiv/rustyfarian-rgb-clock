#!/usr/bin/env bash
set -euo pipefail
# wokwi-check-tests.sh — hardware-free tests for scripts/wokwi-check.sh.
# Quiet on success; pass -v to list each case.
#
# Usage: scripts/wokwi-check-tests.sh [-v]

verbose="${VERBOSE:-0}"
if [ "${1:-}" = "-v" ]; then
    verbose=1
fi

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
CHECK="$SCRIPT_DIR/wokwi-check.sh"
mkdir -p "$ROOT_DIR/tmp"
work="$(mktemp -d "$ROOT_DIR/tmp/wokwi-check-tests.XXXXXX")"
trap 'rm -rf "$work"' EXIT

good='I (300) boot: ESP-IDF v5.3.3
E (900) rustyfarian_rgb_clock: No portal PSK: the `portal_psk` partition holds no valid record, so the portal stays closed
I (910) rustyfarian_rgb_clock: Not provisioned'

write_log() {
    local file="$1" body="$2"
    printf '%s\n' "$body" > "$file.tmp"
    mv "$file.tmp" "$file"
}

total=0
failures=0
expect() {
    local want="$1" label="$2"
    shift 2
    total=$((total + 1))
    local got=0
    "$CHECK" "$@" > "$work/out.txt" 2>&1 || got=$?
    if [ "$got" != "$want" ]; then
        failures=$((failures + 1))
        echo "FAIL: $label (exit $got, wanted $want)"
        cat "$work/out.txt"
    elif [ "$verbose" = 1 ]; then
        echo "ok: $label"
    fi
}

mkdir "$work/pass"
write_log "$work/pass/startup-serial.log" "$good"
write_log "$work/pass/pulse-serial.log" "$good"
expect 0 "expected no-PSK boot passes" success success "$work/pass"
expect 1 "startup outcome failure" failure success "$work/pass"
expect 1 "pulse outcome cancelled" success cancelled "$work/pass"
expect 1 "empty outcome" "" "" "$work/pass"

mkdir "$work/panic"
write_log "$work/panic/startup-serial.log" "$good"
write_log "$work/panic/pulse-serial.log" "$good
Guru Meditation Error: Core 0 panic'ed (Load access fault)"
expect 1 "panic marker fails" success success "$work/panic"

mkdir "$work/abort"
write_log "$work/abort/startup-serial.log" "$good"
write_log "$work/abort/pulse-serial.log" "$good
***ERROR*** A stack overflow in task main has been detected.
Core  0 register dump:
Stack memory:
Rebooting..."
expect 1 "stack overflow abort report fails" success success "$work/abort"

mkdir "$work/reboot"
write_log "$work/reboot/startup-serial.log" "$good"
write_log "$work/reboot/pulse-serial.log" "rst:0x1 (POWERON),boot:0x1c
$good
rst:0xc (SW_CPU),boot:0x1c
$good"
expect 1 "silent second boot fails" success success "$work/reboot"

mkdir "$work/noise"
write_log "$work/noise/startup-serial.log" "$good
E (950) wifi: unrelated error line"
write_log "$work/noise/pulse-serial.log" "rst:0x1 (POWERON),boot:0x1c
E (900) rustyfarian_rgb_clock: No portal PSK: no partition found"
expect 0 "unrelated E line and no-partition variant pass" success success "$work/noise"

for err in "E (920) rustyfarian_rgb_clock::rgb_clock: Failed to create provisioning pulse effect" \
    "W (950) rustyfarian_rgb_clock::rgb_clock: Provisioning pulse update error: buffer too small" \
    "W (950) rustyfarian_rgb_clock::rgb_clock: Provisioning display error: Timeout"; do
    rm -rf "$work/pulse-error"
    mkdir "$work/pulse-error"
    write_log "$work/pulse-error/startup-serial.log" "$good"
    write_log "$work/pulse-error/pulse-serial.log" "$good
$err"
    expect 1 "pulse error fails: ${err#*: }" success success "$work/pulse-error"
done

mkdir "$work/nopsk"
write_log "$work/nopsk/startup-serial.log" "$good"
write_log "$work/nopsk/pulse-serial.log" "I (300) boot: ESP-IDF v5.3.3"
expect 1 "missing No portal PSK line fails" success success "$work/nopsk"

mkdir "$work/missing"
write_log "$work/missing/startup-serial.log" "$good"
expect 1 "missing serial log fails" success success "$work/missing"

if [ "$failures" -gt 0 ]; then
    echo "wokwi-check-tests: $failures of $total cases failed"
    exit 1
fi
echo "wokwi-check-tests: $total cases passed"
