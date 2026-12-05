#!/usr/bin/env bash
set -euo pipefail
# portal-psk-tests.sh — hardware-free regression tests for scripts/portal-psk.sh and
# scripts/write-partition-table.sh, the two scripts that put a portal password on a board.
#
# The password is the one secret this path handles, so the cases pin down where it may
# go: never stdout, stderr or the espflash and sops calls' arguments, only the encrypted
# store and the 0x3a0000 sector. A fake `espflash`, `sops` and `cargo` on PATH keep a
# small board in a directory: a partition table, a PSK sector, and the last password
# that sops was given. The fake encoder writes the same record layout as the real one
# (RCPK, the password, 0xFF padding), so the sector can be checked against the store.
#
# Quiet on success — one summary line, since this runs on every `just verify`.
# Pass -v (or set VERBOSE=1) to list each case.
#
# Usage: scripts/portal-psk-tests.sh [-v]

verbose="${VERBOSE:-0}"
if [ "${1:-}" = "-v" ]; then
    verbose=1
fi

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
PSK_SH="$SCRIPT_DIR/portal-psk.sh"
WPT_SH="$SCRIPT_DIR/write-partition-table.sh"
FIXTURES="$SCRIPT_DIR/partition-fixtures"

work="$ROOT_DIR/tmp/portal-psk-tests"
rm -rf "$work"
mkdir -p "$work/bin" "$work/dev" "$work/target"
dev="$work/dev"
log="$work/fake.log"
last="$work/last.log"
store="$work/store/portal-psk.yaml"
sops_db="$work/sops-db"

cat > "$work/bin/espflash" <<'EOF'
#!/usr/bin/env bash
export LC_ALL=C
sub="${1:-}"
shift || true
printf 'FAKE-espflash %s %s\n' "$sub" "$*" >> "$FAKE_LOG"
args=()
while [ $# -gt 0 ]; do
    case "$1" in
        --port) shift 2 ;;
        *) args+=("$1"); shift ;;
    esac
done
case "$sub" in
    board-info)
        n=$(( $(cat "$FAKE_DEVICE/board-info-count" 2>/dev/null || echo 0) + 1 ))
        printf '%s\n' "$n" > "$FAKE_DEVICE/board-info-count"
        mac="$FAKE_MAC"
        if [ -n "${FAKE_SWAP_AFTER:-}" ] && [ "$n" -gt "$FAKE_SWAP_AFTER" ]; then mac="40:4c:ca:00:00:01"; fi
        printf 'Chip type:         esp32c6 (revision v0.0)\nMAC address:       %s\n' "$mac"
        ;;
    read-flash)
        case "${args[0]}" in
            0x8000)
                if [ -f "$FAKE_DEVICE/table" ]; then
                    cp "$FAKE_DEVICE/table" "${args[2]}"
                else
                    head -c 3072 /dev/zero | tr '\0' '\377' > "${args[2]}"
                fi
                ;;
            0x3a0000)
                if [ -f "$FAKE_DEVICE/psk" ]; then
                    cp "$FAKE_DEVICE/psk" "${args[2]}"
                else
                    head -c 4096 /dev/zero | tr '\0' '\377' > "${args[2]}"
                fi
                ;;
            *) printf 'fake espflash: unexpected read %s\n' "${args[0]}" >&2; exit 99 ;;
        esac
        ;;
    write-bin)
        case "${args[0]}" in
            0x8000)
                cp "${args[1]}" "$FAKE_DEVICE/table"
                if [ "${FAKE_WRITE_CORRUPT:-0}" = 1 ]; then printf 'x' >> "$FAKE_DEVICE/table"; fi
                ;;
            0x3a0000)
                if [ -n "${FAKE_WRITE_DELAY:-}" ]; then sleep "$FAKE_WRITE_DELAY"; fi
                [ "${FAKE_PSK_WRITE_FAIL:-0}" != 1 ] || { printf 'fake espflash: write failed\n' >&2; exit 1; }
                if [ "${FAKE_PSK_WRITE_CORRUPT:-0}" = 1 ]; then
                    { printf 'X'; tail -c +2 "${args[1]}"; } > "$FAKE_DEVICE/psk"
                else
                    cp "${args[1]}" "$FAKE_DEVICE/psk"
                fi
                ;;
            *) printf 'fake espflash: unexpected write %s\n' "${args[0]}" >&2; exit 99 ;;
        esac
        ;;
    partition-table)
        out=""; in=""; i=0
        while [ "$i" -lt "${#args[@]}" ]; do
            case "${args[$i]}" in
                -o) out="${args[$((i + 1))]}"; i=$((i + 2)) ;;
                --to-*) i=$((i + 1)) ;;
                *) in="${args[$i]}"; i=$((i + 1)) ;;
            esac
        done
        if [ "${args[0]}" = --to-binary ]; then
            cp "$in" "$out"
        else
            rows="$(mktemp)"
            bad=0
            while IFS= read -r line || [ -n "$line" ]; do
                l="${line// /}"
                case "$l" in ''|'#'*) continue ;; esac
                if [[ "$l" =~ ^[a-z_0-9]+,(app|data),[a-z_0-9]+,0x[0-9a-f]+,0x[0-9a-f]+,[a-z:]*$ ]]; then
                    printf '%s\n' "$l" >> "$rows"
                else
                    bad=1
                fi
            done < "$in"
            if [ "$bad" = 1 ] || [ ! -s "$rows" ]; then
                rm -f "$rows"
                printf 'fake espflash: not a partition table\n' >&2
                exit 1
            fi
            { printf '# ESP-IDF Partition Table\n'; cat "$rows"; } > "$out"
            rm -f "$rows"
        fi
        ;;
    *)
        printf 'fake espflash: unexpected subcommand %s\n' "$sub" >&2
        exit 99
        ;;
esac
EOF
cat > "$work/bin/sops" <<'EOF'
#!/usr/bin/env bash
printf 'FAKE-sops %s\n' "$*" >> "$FAKE_LOG"
case "${1:-}" in
    set)
        [ "${FAKE_SOPS_FAIL:-0}" != 1 ] || exit 1
        file="$3"
        [ -f "$file" ] || { printf 'fake sops: no such file\n' >&2; exit 1; }
        value="$(cat | sed 's/^"//; s/"$//')"
        touch "$FAKE_SOPS_DB"
        { grep -vF -- "$4"$'\t' "$FAKE_SOPS_DB" || true; printf '%s\t%s\n' "$4" "$value"; } > "$FAKE_SOPS_DB.new"
        mv "$FAKE_SOPS_DB.new" "$FAKE_SOPS_DB"
        case "$4" in *'["device_id"]') ;; *) printf '%s' "$value" > "$FAKE_DEVICE/last-psk" ;; esac
        ;;
    decrypt)
        [ -f "$FAKE_SOPS_DB" ] || exit 1
        line="$(grep -F -- "$3"$'\t' "$FAKE_SOPS_DB")" || exit 1
        printf '%s\n' "${line#*$'\t'}"
        ;;
    unset)
        [ -f "$FAKE_SOPS_DB" ] && grep -qF -- "$3"$'\t' "$FAKE_SOPS_DB" || exit 1
        grep -vF -- "$3"$'\t' "$FAKE_SOPS_DB" > "$FAKE_SOPS_DB.new" || true
        mv "$FAKE_SOPS_DB.new" "$FAKE_SOPS_DB"
        ;;
    --encrypt)
        [ -f "${3:-}" ] || exit 1
        ;;
    *)
        printf 'fake sops: unexpected %s\n' "$*" >&2
        exit 99
        ;;
esac
EOF
cat > "$work/bin/cargo" <<'EOF'
#!/usr/bin/env bash
printf 'FAKE-cargo %s\n' "$*" >> "$FAKE_LOG"
[ "${FAKE_CARGO_FAIL:-0}" != 1 ] || exit 1
host=""; prev=""
for a in "$@"; do
    if [ "$prev" = --target ]; then host="$a"; fi
    prev="$a"
done
dir="$CARGO_TARGET_DIR/$host/debug/examples"
mkdir -p "$dir"
# Write beside the target and rename into place: concurrent runs (the lock race case)
# rebuild while others execute the encoder, and an in-place rewrite would hand them a
# truncated script. A rename swaps the file atomically, as cargo's own uplift does.
tmp="$dir/psk_record.$$"
cat > "$tmp" <<'ENC'
#!/usr/bin/env bash
psk="$(cat)"
{ printf 'RCPK'; printf '%s' "$psk"; head -c 4096 /dev/zero | tr '\0' '\377'; } | head -c 4096
ENC
chmod +x "$tmp"
mv -f "$tmp" "$dir/psk_record"
EOF
chmod +x "$work/bin/espflash" "$work/bin/sops" "$work/bin/cargo"

export PATH="$work/bin:$PATH"
export CARGO_TARGET_DIR="$work/target"
export FAKE_LOG="$log"
export FAKE_DEVICE="$dev"
export FAKE_SOPS_DB="$sops_db"
export FAKE_MAC="40:4c:ca:00:ab:cc"
export PORTAL_PSK_STORE="$store"
export ESPFLASH_PORT=/dev/fake-port
unset DRY_RUN PORTAL_PSK_DEVICE_ID FAKE_CARGO_FAIL FAKE_SOPS_FAIL FAKE_WRITE_CORRUPT || true

# The device id for FAKE_MAC: base MAC + 1 in the last byte, as scripts/device-id.sh computes it.
# Store entries are keyed by the full MAC; the device id is display only.
device_id="rgb-clock-abcd"
board_key="$FAKE_MAC"

set_table() {
    rm -f "$dev/table"
    if [ -n "$1" ]; then cp "$1" "$dev/table"; fi
}

failures=0
total=0

# run_case <name> <want status> <output must contain|-> <log must match (ERE)|-> <log must not match (ERE)|-> -- <command...>
run_case() {
    local name="$1" want_status="$2" needle="$3" must="$4" mustnot="$5"
    shift 6
    total=$((total + 1))
    : > "$log"
    rm -f "$dev/last-psk" "$dev/board-info-count"
    set +e
    output="$("$@" 2>&1)"
    status=$?
    set -e
    cp "$log" "$last"
    local ok=yes reason=""
    if [ "$status" -ne "$want_status" ]; then ok=no; reason="exit $status, wanted $want_status"; fi
    if [ "$needle" != "-" ]; then
        case "$output" in *"$needle"*) ;; *) ok=no; reason="output lacks: $needle" ;; esac
    fi
    if [ "$must" != "-" ] && ! grep -Eq -- "$must" "$last"; then
        ok=no; reason="log lacks: $must"
    fi
    if [ "$mustnot" != "-" ] && grep -Eq -- "$mustnot" "$last"; then
        ok=no; reason="log has a forbidden call: $mustnot"
    fi
    # No 24-character alphanumeric run may reach the terminal: the generated password is one.
    if printf '%s\n' "$output" | grep -Eq '[A-Za-z0-9]{24}'; then
        ok=no; reason="output contains a 24-character alphanumeric run (a password?)"
    fi
    if [ -s "$dev/last-psk" ]; then
        secret="$(cat "$dev/last-psk")"
        case "$output" in *"$secret"*) ok=no; reason="the PSK appeared in the output" ;; esac
        if grep -qF -- "$secret" "$last"; then ok=no; reason="the PSK appeared in the espflash/sops/cargo arguments"; fi
    fi
    if [ "$ok" = yes ]; then
        if [ "$verbose" = "1" ]; then printf 'ok       %s\n' "$name"; fi
    else
        failures=$((failures + 1))
        printf 'FAIL     %s — %s\n' "$name" "$reason" >&2
        printf '%s\n' "$output" | sed 's/^/           /' >&2
        printf '           log: %s\n' "$(tr '\n' '|' < "$last")" >&2
    fi
}

check() {
    total=$((total + 1))
    local name="$1"
    shift
    if "$@"; then
        if [ "$verbose" = "1" ]; then printf 'ok       %s\n' "$name"; fi
    else
        failures=$((failures + 1))
        printf 'FAIL     %s\n' "$name" >&2
    fi
}

mode_of() {
    if [ "$(uname -s)" = Darwin ]; then stat -f %Lp "$1"; else stat -c %a "$1"; fi
}

# --- portal-psk.sh: argument and table guards ----------------------------------

run_case "tier is required" 2 "Usage:" - - -- "$PSK_SH"

set_table "$FIXTURES/bad-psk-missing.csv"
run_case "idf refuses a table without portal_psk before any password is made" 1 \
    "has no portal_psk" - "write-bin|FAKE-sops|FAKE-cargo" -- "$PSK_SH" idf

set_table "$FIXTURES/bad-psk-moved.csv"
run_case "idf refuses a board whose portal_psk row is not at the pinned offset" 1 \
    "not 0x3a0000" - "write-bin|FAKE-sops|FAKE-cargo" -- "$PSK_SH" idf

set_table ""
run_case "idf refuses a blank board that has no readable table" 1 \
    "has no readable partition table" - "write-bin|FAKE-sops|FAKE-cargo" -- "$PSK_SH" idf

set_table "$ROOT_DIR/partitions.csv"
run_case "a store path that git does not ignore is refused before anything is stored" 1 \
    "is not git-ignored" - "write-bin|FAKE-sops|FAKE-cargo" -- env PORTAL_PSK_STORE="$ROOT_DIR/scripts/portal-psk-unignored.yaml" "$PSK_SH" idf

check "the refused store was not created" test ! -e "$ROOT_DIR/scripts/portal-psk-unignored.yaml"

# --- portal-psk.sh: the write -----------------------------------------------------

rm -f "$store"
set_table "$ROOT_DIR/partitions.csv"
run_case "idf writes a PSK sector at 0x3a0000 for the device id" 0 \
    "Portal PSK for $device_id (MAC $board_key) written at 0x3a0000" \
    "write-bin --port /dev/fake-port 0x3a0000" - -- "$PSK_SH" idf

store_created_ok() {
    [ -f "$store" ] && [ "$(mode_of "$store")" = 600 ] && grep -qF -- "--encrypt --in-place $store" "$last"
}
check "the store is created encrypted in place with mode 600" store_created_ok

check "the password is stored under the full MAC, not printed" \
    grep -qF -- "[\"$board_key\"][\"ap_password\"]" "$last"

check "the entry records the short device id for the label" \
    bash -c '[ "$(grep -F "[\"$2\"][\"device_id\"]"$'"'"'\t'"'"' "$1" | cut -f2)" = "$3" ]' _ "$sops_db" "$board_key" "$device_id"

check "the 0x3a0000 sector is 4096 bytes, starts with RCPK and carries the stored password" \
    bash -c '[ "$(wc -c < "$1" | tr -d " ")" -eq 4096 ] && [ "$(head -c 4 "$1")" = RCPK ] && [ "$(head -c 28 "$1" | tail -c 24)" = "$(cat "$2")" ]' _ "$dev/psk" "$dev/last-psk"

check "the password is stored once as pending and once as ap_password" \
    bash -c '[ "$(grep -c "FAKE-sops set.*pending_password" "$1")" -eq 1 ] && [ "$(grep -c "FAKE-sops set.*ap_password" "$1")" -eq 1 ]' _ "$last"

# order_ok <log>: pending is stored before the write, ap_password only after the read-back.
order_ok() {
    local pending write readback promote
    pending="$(grep -n 'FAKE-sops set.*pending_password' "$1" | head -1 | cut -d: -f1)"
    write="$(grep -n 'FAKE-espflash write-bin.*0x3a0000' "$1" | head -1 | cut -d: -f1)"
    readback="$(grep -n 'FAKE-espflash read-flash.*0x3a0000' "$1" | tail -1 | cut -d: -f1)"
    promote="$(grep -n 'FAKE-sops set.*ap_password' "$1" | tail -1 | cut -d: -f1)"
    [ -n "$pending" ] && [ -n "$write" ] && [ -n "$readback" ] && [ -n "$promote" ] \
        && [ "$pending" -lt "$write" ] && [ "$write" -lt "$readback" ] && [ "$readback" -lt "$promote" ]
}
check "pending is stored before the write and promoted only after the read-back" order_ok "$last"

check "a successful run leaves no pending_password on file" \
    bash -c '! grep -q pending_password "$1"' _ "$sops_db"

# --- portal-psk.sh: a failed rotation keeps both passwords on file ----------------

# seed <ap_password> [pending_password] [board password]: reset the store and the board.
old_psk="Oldpass0Oldpass0Oldpass0"
mid_psk="Midpass0Midpass0Midpass0"
seed() {
    printf '{}\n' > "$store"
    printf '["%s"]["ap_password"]\t%s\n' "$board_key" "$1" > "$sops_db"
    if [ -n "${2:-}" ]; then printf '["%s"]["pending_password"]\t%s\n' "$board_key" "$2" >> "$sops_db"; fi
    if [ -n "${3:-}" ]; then
        { printf 'RCPK%s' "$3"; head -c 4096 /dev/zero | tr '\0' '\377'; } | head -c 4096 > "$dev/psk"
    else
        rm -f "$dev/psk"
    fi
}
stored() { grep -F "[\"${2:-$board_key}\"][\"$1\"]"$'\t' "$sops_db" | cut -f2; }
board_psk() { head -c 28 "$dev/psk" | tail -c 24; }

set_table "$ROOT_DIR/partitions.csv"
seed "$old_psk" "" "$old_psk"
run_case "a failed write keeps the board's password as ap_password" 1 \
    "the write to 0x3a0000 failed" "write-bin --port /dev/fake-port 0x3a0000" "FAKE-sops set.*ap_password" \
    -- env FAKE_PSK_WRITE_FAIL=1 "$PSK_SH" idf
check "after a failed write ap_password is still the board's password and the new one is pending" \
    bash -c '[ "$1" = "$2" ] && [ "$1" = "$3" ] && [ -n "$4" ] && [ "$4" != "$1" ]' _ \
    "$(stored ap_password)" "$old_psk" "$(board_psk)" "$(stored pending_password)"

seed "$old_psk" "" "$old_psk"
run_case "a read-back that differs keeps both passwords on file" 1 \
    "differs from the record" "read-flash --port /dev/fake-port 0x3a0000" "FAKE-sops set.*ap_password" \
    -- env FAKE_PSK_WRITE_CORRUPT=1 "$PSK_SH" idf
check "after a bad read-back ap_password is unchanged and the new password is pending" \
    bash -c '[ "$1" = "$2" ] && [ -n "$3" ] && [ "$3" != "$1" ]' _ \
    "$(stored ap_password)" "$old_psk" "$(stored pending_password)"

seed "$old_psk" "$mid_psk" "$mid_psk"
run_case "a pending password the board holds is promoted before the new rotation" 0 \
    "it is now the stored ap_password" "FAKE-sops unset" - -- "$PSK_SH" idf
check "after promotion and rotation ap_password equals the board and nothing is pending" \
    bash -c '[ "$1" = "$2" ] && [ "$1" != "$3" ] && [ "$1" != "$4" ] && [ -z "$5" ]' _ \
    "$(stored ap_password)" "$(board_psk)" "$old_psk" "$mid_psk" "$(stored pending_password)"

check "every board command of the run went to the pinned port" \
    bash -c '! grep "^FAKE-espflash" "$1" | grep -v "FAKE-espflash partition-table" | grep -vq -- "--port /dev/fake-port"' _ "$last"

# --- portal-psk.sh: one board for the whole run ----------------------------------

seed "$old_psk" "" "$old_psk"
run_case "a board swapped before the write gets nothing" 1 \
    "is no longer $device_id; stopped before the write" - "write-bin" \
    -- env FAKE_SWAP_AFTER=1 "$PSK_SH" idf
check "after a swap before the write the board and ap_password are unchanged" \
    bash -c '[ "$1" = "$2" ] && [ "$1" = "$3" ]' _ "$(stored ap_password)" "$old_psk" "$(board_psk)"

seed "$old_psk" "" "$old_psk"
run_case "a board swapped after the write is not promoted" 1 \
    "stopped before storing the password as ap_password" "write-bin --port /dev/fake-port 0x3a0000" "FAKE-sops set.*ap_password" \
    -- env FAKE_SWAP_AFTER=2 "$PSK_SH" idf
check "after a swap past the write ap_password is unchanged and the new password is pending" \
    bash -c '[ "$1" = "$2" ] && [ -n "$3" ] && [ "$3" != "$1" ]' _ \
    "$(stored ap_password)" "$old_psk" "$(stored pending_password)"

seed "$old_psk" "" "$old_psk"
mkdir -p "$work/no-ports"
run_case "no unique port stops the run before any board command" 1 \
    "could not pin one board" - "FAKE-espflash|FAKE-sops" \
    -- env -u ESPFLASH_PORT DETECT_PORT_DEV_DIR="$work/no-ports" "$PSK_SH" idf

seed "$old_psk" "$mid_psk" "$old_psk"
run_case "a pending password the board does not hold is dropped" 0 \
    "its pending password is dropped" "FAKE-sops unset" - -- "$PSK_SH" idf
check "after dropping, ap_password equals the board and nothing is pending" \
    bash -c '[ "$1" = "$2" ] && [ "$1" != "$3" ] && [ "$1" != "$4" ] && [ -z "$5" ]' _ \
    "$(stored ap_password)" "$(board_psk)" "$old_psk" "$mid_psk" "$(stored pending_password)"

# --- portal-psk.sh: a failed step stops the run --------------------------------

set_table "$ROOT_DIR/partitions.csv"
run_case "a failed store stops the run before the board is written" 1 \
    "nothing was written to the board" - "write-bin" -- env FAKE_SOPS_FAIL=1 "$PSK_SH" idf

run_case "a failed encoder build stops the run before any store or write" 1 \
    "the psk_record encoder did not build" - "write-bin|FAKE-sops set" -- env FAKE_CARGO_FAIL=1 "$PSK_SH" idf

set_table ""
run_case "hal tier needs no table and writes the same offset" 0 \
    "written at 0x3a0000" "write-bin --port /dev/fake-port 0x3a0000" "read-flash --port /dev/fake-port 0x8000" -- "$PSK_SH" hal

# --- portal-psk.sh: entries per board, one run per store --------------------------

twin_mac="40:4c:ca:01:ab:cc"
set_table "$ROOT_DIR/partitions.csv"
seed "$old_psk" "" "$old_psk"
run_case "a first board gets its own entry" 0 \
    "Portal PSK for $device_id (MAC $board_key)" - - -- "$PSK_SH" idf
first_psk="$(stored ap_password)"
run_case "a second board with the same device id gets a separate entry" 0 \
    "Portal PSK for $device_id (MAC $twin_mac)" - - -- env FAKE_MAC="$twin_mac" "$PSK_SH" idf
check "two boards sharing a device id keep two passwords" \
    bash -c '[ -n "$1" ] && [ "$1" = "$2" ] && [ -n "$3" ] && [ "$3" != "$1" ]' _ \
    "$first_psk" "$(stored ap_password)" "$(stored ap_password "$twin_mac")"

check "no store lock is left after a successful run" test ! -e "$store.lock"

seed "$old_psk" "" "$old_psk"
printf '%s\n' "$$" > "$store.lock"
run_case "a store held by a live run is refused before any store or write" 1 \
    "another write-portal-psk run (pid $$) holds" - "FAKE-sops set|write-bin" -- "$PSK_SH" idf
check "the refused run leaves the other run's lock in place" \
    bash -c '[ "$(cat "$1")" = "$2" ]' _ "$store.lock" "$$"
rm -f "$store.lock"

seed "$old_psk" "" "$old_psk"
: > "$store.lock"
run_case "a lock without a pid counts as held and is never removed" 1 \
    "held by pid <none>, which is not running; remove it by hand" - "FAKE-sops set|write-bin" -- "$PSK_SH" idf
check "the pid-less lock is still in place" test -e "$store.lock"
rm -f "$store.lock"

seed "$old_psk" "" "$old_psk"
( sleep 0 ) & stale_pid=$!
wait "$stale_pid"
printf '%s\n' "$stale_pid" > "$store.lock"
run_case "a lock left by a finished run stops the run and names the file" 1 \
    "held by pid $stale_pid, which is not running; remove it by hand" - "FAKE-sops set|write-bin" -- "$PSK_SH" idf
check "the stale lock is left for the operator to remove" \
    bash -c '[ "$(cat "$1")" = "$2" ]' _ "$store.lock" "$stale_pid"
rm -f "$store.lock"
run_case "after the operator removes the stale lock the run succeeds" 0 \
    "Portal PSK for $device_id" "write-bin --port /dev/fake-port 0x3a0000" - -- "$PSK_SH" idf

# Four runs started together: the write is slowed so they overlap, and exactly the runs
# that did not get the lock are refused; the store must end consistent with the board.
seed "$old_psk" "" "$old_psk"
race="$work/race"
rm -rf "$race"; mkdir -p "$race"
for i in 1 2 3 4; do
    ( set +e; FAKE_WRITE_DELAY=1 "$PSK_SH" idf > "$race/out.$i" 2>&1; printf '%s\n' "$?" > "$race/status.$i" ) &
done
wait
race_ok() {
    local ok=0 refused=0 i
    for i in 1 2 3 4; do
        case "$(cat "$race/status.$i")" in
            0) ok=$((ok + 1)) ;;
            1) if grep -q "holds $store.lock" "$race/out.$i"; then refused=$((refused + 1)); fi ;;
        esac
    done
    if [ $((ok + refused)) -ne 4 ]; then
        for i in 1 2 3 4; do
            case "$(cat "$race/status.$i")" in
                0) ;;
                *) grep -q "holds $store.lock" "$race/out.$i" \
                    || sed "s/^/           race run $i: /" "$race/out.$i" >&2 ;;
            esac
        done
    fi
    [ "$ok" -ge 1 ] && [ "$refused" -ge 1 ] && [ $((ok + refused)) -eq 4 ]
}
check "concurrent runs: each either wins the lock or is refused, at least one of each" race_ok
check "concurrent runs: ap_password equals the board and nothing is pending" \
    bash -c '[ -n "$1" ] && [ "$1" = "$2" ] && [ -z "$3" ]' _ \
    "$(stored ap_password)" "$(board_psk)" "$(stored pending_password)"
check "concurrent runs: no lock or lock temp file is left" \
    bash -c '! ls "$1".lock* >/dev/null 2>&1' _ "$store"
check "concurrent runs: no password reached the terminal" \
    bash -c '! cat "$1"/out.* | grep -Eq "[A-Za-z0-9]{24}"' _ "$race"

seed "$old_psk" "" "$old_psk"
run_case "a failed run releases its lock" 1 \
    "the write to 0x3a0000 failed" - - -- env FAKE_PSK_WRITE_FAIL=1 "$PSK_SH" idf
check "no store lock is left after a failed run" test ! -e "$store.lock"

# --- portal-psk.sh: the store file itself -----------------------------------------

seed "$old_psk" "" "$old_psk"
chmod 644 "$store"
run_case "an existing store with broad permissions is made private" 0 \
    "Portal PSK for $device_id" - - -- "$PSK_SH" idf
check "the existing store is mode 600 after the run" test "$(mode_of "$store")" = 600

seed "$old_psk" "" "$old_psk"
mv "$store" "$store.real"
ln -s "$store.real" "$store"
run_case "a store that is a symlink is refused" 1 \
    "is a symlink; refusing to use it" - "FAKE-sops|write-bin" -- "$PSK_SH" idf
rm -f "$store"; mv "$store.real" "$store"

# --- portal-psk.sh: DRY_RUN ---------------------------------------------------------

rm -f "$store"
set_table "$ROOT_DIR/partitions.csv"
run_case "DRY_RUN prints the device write and touches neither board nor store" 0 \
    "write-bin 0x3a0000" "FAKE-cargo" "FAKE-espflash|FAKE-sops" -- env DRY_RUN=1 PORTAL_PSK_DEVICE_ID="$device_id" PORTAL_PSK_MAC="$board_key" "$PSK_SH" idf

check "DRY_RUN never creates the store" test ! -e "$store"

check "DRY_RUN leaves the board's table as it was" \
    cmp -s "$dev/table" "$ROOT_DIR/partitions.csv"

# --- partition-table constants --------------------------------------------------

check "partitions.csv pins portal_psk at 0x3a0000 with a 0x1000 size" \
    bash -c 'awk -F, '\''{ n = $1; gsub(/[[:space:]]/, "", n); if (n == "portal_psk") { o = $4; s = $5; gsub(/[[:space:]]/, "", o); gsub(/[[:space:]]/, "", s); if (o == "0x3a0000" && s == "0x1000") ok = 1 } } END { exit !ok }'\'' "$1"' _ "$ROOT_DIR/partitions.csv"

check "the esp-hal PSK_OFFSET, where declared, equals 0x3a0000" \
    bash -c 'src="$1/crates/rustyfarian-esp-hal-rgb-clock/src"; [ -d "$src" ] || exit 0; off="$(grep -rhE "PSK_OFFSET[[:space:]]*(:[^=]*)?=" "$src" 2>/dev/null | grep -oE "0x[0-9a-fA-F_]+" | head -1 || true)"; [ -z "$off" ] || [ "$(printf %s "$off" | tr -d _)" = 0x3a0000 ]' _ "$ROOT_DIR"

# --- check-hal-image-size.sh: the esp-hal image ends before portal_psk --------------

HAL_CHECK="$SCRIPT_DIR/check-hal-image-size.sh"
head -c $((0x3a0000 - 0x10000)) /dev/zero > "$work/hal-fits.bin"
head -c $((0x3a0000 - 0x10000 + 1)) /dev/zero > "$work/hal-too-big.bin"
run_case "an esp-hal image that ends exactly at portal_psk passes" 0 \
    "ends at 0x3a0000, before portal_psk" - - -- env CHECK_IMAGE_BIN="$work/hal-fits.bin" "$HAL_CHECK" c3
run_case "an esp-hal image one byte into portal_psk is refused" 1 \
    "past portal_psk at 0x3a0000 (1 bytes too big)" - - -- env CHECK_IMAGE_BIN="$work/hal-too-big.bin" "$HAL_CHECK" c3
rm -f "$work/hal-fits.bin" "$work/hal-too-big.bin"

# --- write-partition-table.sh ---------------------------------------------------------

junk="$work/short.csv"
printf 'nvs, data, nvs, 0x9000, 0x6000,\n' > "$junk"

set_table "$FIXTURES/bad-psk-missing.csv"
run_case "the five-row table is migrated and only 0x8000 is written" 0 \
    "portal_psk is added at 0x3a0000; run just write-portal-psk next" "write-bin --port /dev/fake-port 0x8000" "0x3a0000|0x9000" -- "$WPT_SH"

check "the five-row migration leaves the device table equal to partitions.csv" \
    cmp -s "$dev/table" "$ROOT_DIR/partitions.csv"

check "the migration issues exactly one write-bin" \
    bash -c '[ "$(grep -c "FAKE-espflash write-bin" "$1")" -eq 1 ]' _ "$last"

set_table "$ROOT_DIR/partitions.csv"
run_case "a table that already matches partitions.csv is left alone" 0 \
    "already matches partitions.csv" - "write-bin" -- "$WPT_SH"

set_table "$FIXTURES/bad-psk-moved.csv"
run_case "a misplaced portal_psk row is moved, and the move is announced" 0 \
    "portal_psk moves from 0x3b0000 to 0x3a0000; the record at 0x3b0000 is not copied" "write-bin --port /dev/fake-port 0x8000" - -- "$WPT_SH"

set_table "$junk"
run_case "a table that is neither layout is refused" 1 \
    "differs from partitions.csv in more than the portal_psk row" - "write-bin" -- "$WPT_SH"

set_table "$FIXTURES/bad-psk-geometry.csv"
run_case "a table with the five names but a moved ota_1 is refused" 1 \
    "differs from partitions.csv in more than the portal_psk row" - "write-bin" -- "$WPT_SH"

set_table "$FIXTURES/bad-psk-flags.csv"
run_case "a table whose only difference is a flag is refused" 1 \
    "geometry or flags" - "write-bin" -- "$WPT_SH"

set_table "$FIXTURES/bad-psk-missing.csv"
run_case "a board swapped between the table check and the write gets nothing" 1 \
    "is no longer the one whose table was checked" - "write-bin" -- env FAKE_SWAP_AFTER=1 "$WPT_SH"

check "the swapped migration left the device table as it was" \
    cmp -s "$dev/table" "$FIXTURES/bad-psk-missing.csv"

set_table "$FIXTURES/bad-psk-missing.csv"
run_case "no unique port stops the migration before any board command" 1 \
    "could not pin one board" - "FAKE-espflash board-info|read-flash|write-bin" \
    -- env -u ESPFLASH_PORT DETECT_PORT_DEV_DIR="$work/no-ports" "$WPT_SH"

set_table ""
run_case "a blank 0x8000 is refused as not a partition table" 1 \
    "is not a partition table; refusing to write over it" - "write-bin" -- "$WPT_SH"

set_table "$FIXTURES/bad-psk-missing.csv"
run_case "a read-back that differs fails the run" 1 \
    "differs from partitions.csv" "write-bin --port /dev/fake-port 0x8000" - -- env FAKE_WRITE_CORRUPT=1 "$WPT_SH"

set_table "$FIXTURES/bad-psk-missing.csv"
run_case "DRY_RUN reads and writes nothing on the board" 0 \
    "[dry-run] would run" "partition-table" "read-flash|write-bin" -- env DRY_RUN=1 "$WPT_SH"

# --- portal-check secrets ------------------------------------------------------------

CHECK_SH="$SCRIPT_DIR/portal-check.sh"
check_psk="check-psk-Zx9<&>q7"
check_mac="84:fc:e6:00:aa:00"
mkdir -p "$(dirname "$store")"
printf '%s:\n    device_id: rgb-clock-aa01\n    ap_password: ENC[fake]\n' "$check_mac" > "$store"
printf '["%s"]["ap_password"]\t%s\n' "$check_mac" "$check_psk" > "$sops_db"
printf 'boot line\nno secret here\n' > "$work/clean.log"
printf 'boot line\npsk=%s\n' "$check_psk" > "$work/raw.log"
printf 'boot line\n%s\n' "$(printf '%s' "$check_psk" | base64)" > "$work/base64.log"
printf '<input value="check-psk-Zx9&lt;&amp;&gt;q7">\n' > "$work/escaped.html"

printf '%s\n' "$(printf 'xy%s and more' "$check_psk" | base64)" > "$work/base64-offset.log"
printf 'psk=%s\n' "$(printf '%s' "$check_psk" | od -An -tx1 | tr -d ' \n')" > "$work/hex.log"
printf 'PskBuf([%s])\n' "$(printf '%s' "$check_psk" | od -An -tu1 | tr -s ' \n' ' ' | sed 's/^ //; s/ $//; s/ /, /g')" > "$work/decimal.log"
printf 'ap_password=check-psk-Zx9%%3C%%26%%3Eq7\n' > "$work/urlencoded.log"
printf 'a page with spaces\n' > "$work/saved page.html"

# No form of the PSK may reach the terminal, whichever file triggered the finding.
secrets_case() {
    local name="$1" want="$2" needle="$3"
    shift 3
    run_case "$name" "$want" "$needle" - - -- "$CHECK_SH" secrets "$@"
    check "$name: the output holds no PSK" \
        bash -c '! printf "%s" "$1" | grep -qF -e "$2" -e "$3"' _ "$output" "$check_psk" "$(printf '%s' "$check_psk" | base64)"
}

secrets_case "a file without the PSK passes the secrets check" 0 \
    "RESULT: PASS, the PSK is absent" aa01 "$work/clean.log"
secrets_case "a file name with spaces is one file" 0 \
    "saved page.html: 19 bytes, PSK occurrences 0" aa01 "$work/saved page.html"
secrets_case "a raw PSK fails the secrets check and is not echoed" 1 \
    "RESULT: FAIL, the PSK was found" rgb-clock-aa01 "$work/clean.log" "$work/raw.log"
secrets_case "a base64 PSK fails the secrets check" 1 \
    "(base64-0)" aa01 "$work/base64.log"
secrets_case "a base64 PSK inside longer data fails the secrets check" 1 \
    "(base64-2)" aa01 "$work/base64-offset.log"
secrets_case "an HTML-escaped PSK fails the secrets check" 1 \
    "(html-escaped)" aa01 "$work/escaped.html"
secrets_case "a URL-encoded PSK fails the secrets check" 1 \
    "url-encoded" aa01 "$work/urlencoded.log"
secrets_case "a hex PSK fails the secrets check" 1 \
    "(hex-lower)" aa01 "$work/hex.log"
secrets_case "a PSK printed as decimal bytes fails the secrets check" 1 \
    "(bytes-decimal)" aa01 "$work/decimal.log"
secrets_case "the MAC names the clock too" 1 \
    "RESULT: FAIL, the PSK was found" "$check_mac" "$work/raw.log"
secrets_case "a clock that is not on file cannot be checked" 2 \
    "rgb-clock-bb02 is not in" bb02 "$work/clean.log"
# Two boards on file under one device id: the id alone must not pick one of them.
other_mac="84:fc:e6:00:bb:00"
printf '%s:\n    device_id: rgb-clock-aa01\n    ap_password: ENC[fake]\n' "$other_mac" >> "$store"
printf '["%s"]["ap_password"]\t%s\n' "$other_mac" "other-psk-Qw3rty77" >> "$sops_db"
secrets_case "a device id that two boards share is refused" 2 \
    "matches several clocks; use the MAC" aa01 "$work/raw.log"
secrets_case "the MAC picks the right board of the two" 1 \
    "RESULT: FAIL, the PSK was found" "$check_mac" "$work/raw.log"
secrets_case "the other board's PSK is absent from the same file" 0 \
    "RESULT: PASS, the PSK is absent" "$other_mac" "$work/raw.log"
# The clock is on file, but sops cannot decrypt: neither a finding nor a pass.
: > "$sops_db"
secrets_case "a failing sops is no finding and no pass" 2 \
    "could not read the portal password" "$check_mac" "$work/raw.log"
rm -rf "$(dirname "$store")" "$sops_db"

# --- leftovers --------------------------------------------------------------------

check "no portal-psk or partition-table record is left under tmp/" \
    bash -c '! ls "$1" 2>/dev/null | grep -Eq "^(portal-psk|partition-table)\."' _ "$ROOT_DIR/tmp"

if [ "$failures" -ne 0 ]; then
    printf '\n%d of %d portal-psk cases failed.\n' "$failures" "$total" >&2
    exit 1
fi
printf '\nAll %d portal-psk cases passed.\n' "$total"
