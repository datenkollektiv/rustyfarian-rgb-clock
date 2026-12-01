#!/usr/bin/env bash
set -euo pipefail
# wokwi-check.sh — classify the results of the Wokwi CI scenarios.
#
# Fails (exit 1) when a scenario outcome is not "success", when a serial log is missing or
# empty, when a log lacks the expected "No portal PSK" line (ADR-008 point 6), or when a log
# holds a panic or abort marker, a red pulse error or more than one ROM reset banner (a reboot). The expected ERROR line itself is never a failure.
#
# Usage: scripts/wokwi-check.sh <startup-outcome> <pulse-outcome> [log-dir]
# The log directory defaults to screenshots/.

startup="${1:-}"
pulse="${2:-}"
dir="${3:-screenshots}"
fail=0

for pair in "startup:$startup" "pulse:$pulse"; do
    if [ "${pair#*:}" != "success" ]; then
        echo "::error::Wokwi ${pair%%:*} scenario outcome is '${pair#*:}', expected success"
        fail=1
    fi
done

markers='Guru Meditation|panicked at|abort\(\) was called|Stack protection fault|Backtrace:|\*\*\*ERROR\*\*\*|register dump|Rebooting\.\.\.'
# The pulse thread logs its start line before it builds the effect or writes the LEDs
# (src/rgb_clock.rs), so these lines mean the screenshots may show a dark ring.
pulse_errors='Failed to create provisioning pulse effect|Provisioning pulse update error|Provisioning display error'
for name in startup pulse; do
    log="$dir/$name-serial.log"
    if [ ! -s "$log" ]; then
        echo "::error::Wokwi $name serial log is missing or empty: $log"
        fail=1
        continue
    fi
    if grep -Eq "$markers" "$log"; then
        echo "::error::Panic or abort marker in Wokwi $name serial log"
        fail=1
    fi
    if grep -Eq "$pulse_errors" "$log"; then
        echo "::error::Red pulse error in Wokwi $name serial log (the ring may be dark)"
        fail=1
    fi
    if [ "$(grep -c 'rst:0x' "$log")" -gt 1 ]; then
        echo "::error::Wokwi $name serial log shows more than one ROM reset banner (reboot)"
        fail=1
    fi
    if ! grep -q "No portal PSK" "$log"; then
        echo "::error::Wokwi $name serial log lacks the expected 'No portal PSK' line"
        fail=1
    fi
done

exit "$fail"
