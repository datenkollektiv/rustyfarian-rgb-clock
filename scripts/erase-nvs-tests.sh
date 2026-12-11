#!/usr/bin/env bash
set -euo pipefail
# erase-nvs-tests.sh — hardware-free regression tests for scripts/erase-nvs.sh.
#
# erase-nvs.sh is destructive: it must erase the `nvs` partition and nothing else (the
# portal PSK stays), never reach an ambiguous port, and refuse a table whose `nvs` row no
# longer matches espflash's default one. A fake `espflash` on PATH records each call
# instead of running it; DETECT_PORT_DEV_DIR stages zero, one or several ports.
#
# Quiet on success — one summary line, since this runs on every `just verify`.
# Pass -v (or set VERBOSE=1) to list each case.
#
# Usage: scripts/erase-nvs-tests.sh [-v]

verbose="${VERBOSE:-0}"
if [ "${1:-}" = "-v" ]; then
    verbose=1
fi

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
SUT="$SCRIPT_DIR/erase-nvs.sh"
TABLE="$ROOT_DIR/partitions.csv"

work="$ROOT_DIR/tmp/erase-nvs-tests"
rm -rf "$work"
mkdir -p "$work/bin"

cat > "$work/bin/espflash" <<'EOF'
#!/usr/bin/env bash
printf 'FAKE-ESPFLASH %s\n' "$*" >> "$FAKE_LOG"
EOF
chmod +x "$work/bin/espflash"

log="$work/espflash.log"
devdir="$work/dev"
stage_ports() {
    rm -rf "$devdir"
    mkdir -p "$devdir"
    local i
    for i in $(seq 1 "$1"); do
        : > "$devdir/cu.usbmodemFAKE$i"
        : > "$devdir/ttyUSB$i"
    done
}
# scripts/detect-port.sh scans cu.* on macOS and ttyUSB*/ttyACM* on Linux; each sees only its own name.
case "$(uname -s)" in
    Darwin) one_port="$devdir/cu.usbmodemFAKE1" ;;
    *) one_port="$devdir/ttyUSB1" ;;
esac

# table_with <name> <offset> <size>: partitions.csv with the nvs row's offset and size replaced.
table_with() {
    awk -F, -v OFS=, -v o="$2" -v s="$3" '{ n = $1; gsub(/[[:space:]]/, "", n); if (n == "nvs") { $4 = " " o; $5 = " " s } print }' \
        "$TABLE" > "$work/$1.csv"
    grep -qF -- "$2" "$work/$1.csv" || { printf 'erase-nvs-tests: could not stage %s from %s\n' "$1" "$TABLE" >&2; exit 1; }
    printf '%s' "$work/$1.csv"
}
moved="$(table_with moved 0xa000 0x6000)"
resized="$(table_with resized 0x9000 0x5000)"
suffix="$(table_with suffix 1M 0x6000)"
trailing="$(table_with trailing 0x9000 0x6000z)"
injected="$(table_with injected 'ROOT_DIR[$(touch${IFS}PWNED)]' 0x6000)"

failures=0
total=0

# run_case <name> <ports> <expected status> <output must contain> <log must equal|-> -- <command...>
# The log is "-" when no espflash call may happen.
run_case() {
    local name="$1" ports="$2" want_status="$3" needle="$4" want_log="$5"
    shift 6
    total=$((total + 1))
    stage_ports "$ports"
    : > "$log"
    set +e
    output="$(env -u ESPFLASH_PORT -u DRY_RUN PATH="$work/bin:$PATH" FAKE_LOG="$log" \
        DETECT_PORT_DEV_DIR="$devdir" "$@" 2>&1)"
    status=$?
    set -e
    local ok=yes
    if [ "$status" -ne "$want_status" ]; then ok=no; fi
    case "$output" in *"$needle"*) ;; *) ok=no ;; esac
    if [ "$want_log" = "-" ]; then
        if [ -s "$log" ]; then ok=no; fi
    elif [ "$(cat "$log")" != "$want_log" ]; then
        ok=no
    fi
    if [ "$ok" = "yes" ]; then
        if [ "$verbose" = "1" ]; then printf 'ok       %s\n' "$name"; fi
    else
        failures=$((failures + 1))
        printf 'FAIL     %s — exit %d (wanted %d)\n' "$name" "$status" "$want_status" >&2
        printf '           wanted output substring: %s\n' "$needle" >&2
        printf '           wanted log: %s\n' "$want_log" >&2
        printf '%s\n' "$output" | sed 's/^/           /' >&2
        printf '           log: %s\n' "$(cat "$log")" >&2
    fi
}

run_case "one board: erases only the nvs label, by the repo's table, on that port" 1 \
    0 "the portal PSK and the apps are kept" \
    "FAKE-ESPFLASH erase-parts --port $one_port --partition-table $TABLE nvs" -- \
    "$SUT"
run_case "several boards: refused, nothing is erased" 2 \
    1 "no unique serial port" - -- \
    "$SUT"
run_case "no board: refused, nothing is erased" 0 \
    1 "no unique serial port" - -- \
    "$SUT"
run_case "ESPFLASH_PORT picks the board among several" 2 \
    0 "Erased nvs" \
    "FAKE-ESPFLASH erase-parts --port /dev/fake-chosen --partition-table $TABLE nvs" -- \
    env ESPFLASH_PORT=/dev/fake-chosen "$SUT"
run_case "DRY_RUN prints the command and calls no espflash" 1 \
    0 "erase-parts --partition-table $TABLE nvs" - -- \
    env DRY_RUN=1 "$SUT"
run_case "an nvs row away from espflash's default offset is refused" 1 \
    1 "not 0x9000 with 0x6000" - -- \
    env PARTITIONS_CSV="$moved" "$SUT"

run_case "an nvs row with another size is refused" 1 \
    1 "not 0x9000 with 0x6000" - -- \
    env PARTITIONS_CSV="$resized" "$SUT"
run_case "a unit suffix in the offset is refused, not read as a number" 1 \
    1 "not 0x9000 with 0x6000" - -- \
    env PARTITIONS_CSV="$suffix" "$SUT"
run_case "trailing garbage in the size is refused" 1 \
    1 "not 0x9000 with 0x6000" - -- \
    env PARTITIONS_CSV="$trailing" "$SUT"
run_case "an offset that would run a command in arithmetic is refused and runs nothing" 1 \
    1 "not 0x9000 with 0x6000" - -- \
    env PARTITIONS_CSV="$injected" "$SUT"
total=$((total + 1))
if [ -e "$PWD/PWNED" ] || [ -e "$ROOT_DIR/PWNED" ]; then
    failures=$((failures + 1))
    printf 'FAIL     the injected offset ran a command (PWNED exists)\n' >&2
    rm -f "$PWD/PWNED" "$ROOT_DIR/PWNED"
elif [ "$verbose" = "1" ]; then
    printf 'ok       the injected offset ran no command\n'
fi

if [ "$failures" -ne 0 ]; then
    printf 'erase-nvs-tests: %d of %d cases failed\n' "$failures" "$total" >&2
    exit 1
fi
printf 'erase-nvs-tests: %d cases passed\n' "$total"
