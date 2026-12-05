#!/usr/bin/env bash
set -euo pipefail
# ddi-switch-log.sh — print the boot and update lines of the serial captures of a DDI tier switch.
# Usage: scripts/ddi-switch-log.sh [dir]
#   dir: holds the captures written by `just monitor-log <dir>/switch-serial*.log` (default tmp/ddi-switch)
# Reads every switch-serial*.log in name order, strips colour codes, replaces IPv4 addresses and
# prints only the lines that decide a leg. The last line counts boots, admissions, healthy images
# and rollbacks, and says whether a capture is still running. Read-only: touches no board.

dir="${1:-tmp/ddi-switch}"
shopt -s nullglob
logs=("$dir"/switch-serial*.log)
if [ ${#logs[@]} -eq 0 ]; then
    printf 'FAIL no switch-serial*.log in %s; start one with: just monitor-log %s/switch-serial.log\n' "$dir" "$dir" >&2
    exit 1
fi

keep='rst:0x|Loaded app from|DDI running version|rustyfarian-esp-hal-rgb-clock [0-9]|Firmware version override|\[flash\]|\[nvs\] nvs at|boot slot noted|Provisioned|\[ota\] slots:|boot reconciliation|admitted: version|DDI download from|boot slot selected|new image booted|is healthy|delivered; the action|stayed unhealthy|rolling back|refus|OutOfBounds|panic|Guru Meditation|\[mqtt\] connected|First tick|DDI poll answered: (Unauthorized|NotFound)'
lines="$(cat "${logs[@]}" | sed -e $'s/\x1b\\[[0-9;]*m//g' | grep -aE "$keep" | sed -E 's/([0-9]{1,3}\.){3}[0-9]{1,3}/<ip>/g' || true)"
printf '%s\n' "$lines"

count() { printf '%s\n' "$lines" | grep -acE "$1" || true; }
if pgrep -f 'espflash monitor' >/dev/null 2>&1; then capture=running; else capture=stopped; fi
printf 'ddi-switch-log: %s boots, %s admitted, %s healthy, %s rollbacks, capture %s\n' \
    "$(count 'rst:0x')" "$(count 'admitted: version')" "$(count 'is healthy')" "$(count 'stayed unhealthy|rolling back')" "$capture"
