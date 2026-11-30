#!/usr/bin/env bash
set -euo pipefail
# portal-psk.sh — give one board its own portal password: a fresh random PSK, stored
# for the fleet in shared-secrets/portal-psk.yaml and written to the board's
# portal_psk partition over USB.
#
# Usage: scripts/portal-psk.sh <idf|hal>
#   idf  ESP-IDF tier: the board's partition table must already contain portal_psk
#        (`just write-partition-table` migrates a board flashed before portal_psk existed)
#   hal  esp-hal tier: the record is read from the fixed PSK_OFFSET, no table is involved
#
# Order matters. The record is built and checked locally, the password is stored and
# read back before anything is written to the board, and a failed store stops the run:
# a portal password that nobody has on file is worse than no write at all.
#
# A rotation keeps both passwords on file until the board confirms the new one. The new
# password is stored as `pending_password` next to the current `ap_password`; only when
# the sector read back from the board equals the new record does it replace
# `ap_password`. A failed or interrupted write therefore leaves whichever password the
# board holds in the store, and the next run compares a leftover `pending_password` with
# the board's sector: on a match it is promoted, otherwise it is dropped.
#
# Store entries are keyed by the board's full MAC; the short device id (the SSID suffix,
# shared by any two boards whose MACs end alike) is kept in the entry for the label only.
# The serial port is pinned once (ESPFLASH_PORT) and the MAC is checked again before
# every write, so a board unplugged mid-run and replaced by another never gets a password
# filed under the first board's entry. A lock next to the store lets one run at a time
# hold it from reconciliation through promotion.
#
# The password is never printed, never passed as an argument, and never written
# outside the encrypted store, the board and a temporary record under tmp/ that is
# removed on exit.
#
# DRY_RUN=1 prints every step and touches neither the board nor the store. The device
# id and MAC then come from PORTAL_PSK_DEVICE_ID and PORTAL_PSK_MAC, because reading the board resets it.
# PORTAL_PSK_STORE overrides the store path; scripts/portal-psk-tests.sh uses it.

tier="${1:-}"
case "$tier" in
    idf|hal) ;;
    *) printf 'Usage: %s <idf|hal>\n' "$0" >&2; exit 2 ;;
esac

umask 077
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
cd "$ROOT_DIR"

die() { printf 'Error: %s\n' "$*" >&2; exit 1; }

dry_run="${DRY_RUN:-0}"
store="${PORTAL_PSK_STORE:-$ROOT_DIR/shared-secrets/portal-psk.yaml}"

# The store lists every board's device id, so it must never be committable to this public
# repository: refuse unless git ignores it, before anything is stored or flashed.
git check-ignore -q "$store" \
    || die "$store is not git-ignored; add shared-secrets/ to .gitignore first (nothing was stored or written)"

# The write address comes from the table itself, so the sector cannot drift from partitions.csv.
offset="$(awk -F, '{ n = $1; gsub(/[[:space:]]/, "", n); if (n == "portal_psk") { o = $4; gsub(/[[:space:]]/, "", o); print o; exit } }' partitions.csv)"
[ -n "$offset" ] || die "partitions.csv has no portal_psk row"

# run <cmd...>: execute, or under DRY_RUN print the exact command instead.
run() {
    if [ "$dry_run" = "1" ]; then
        printf '[dry-run] would run:'
        printf ' %q' "$@"
        printf '\n'
    else
        "$@"
    fi
}

# Abandoned records from an interrupted run (a power cut skips the EXIT trap) are swept
# after an hour; the sweep matches only this script's directories.
mkdir -p "$ROOT_DIR/tmp"
find "$ROOT_DIR/tmp" -maxdepth 1 -type d -name 'portal-psk.*' -mmin +60 -exec rm -rf {} + 2>/dev/null || true
work="$(mktemp -d "$ROOT_DIR/tmp/portal-psk.XXXXXX")"
# One run at a time per store: `sops set` rewrites the whole file, and the pending entry
# must not change between this run's write and its promotion. The lock is a file next to
# the store that names the owner's pid. It is created atomically: the pid goes into a
# private file first, which is then hard-linked to the lock name, so the lock never exists
# without its pid and two runs can never both create it. A lock this run did not create is
# never removed automatically, not even a stale one, because deciding "stale" and removing
# it is itself a race; the run stops and names the file to remove by hand.
lock="$store.lock"
lock_held=""
release_lock() {
    if [ -n "$lock_held" ]; then rm -f "$lock"; fi
}
take_lock() {
    local mine holder
    mkdir -p "$(dirname "$store")"
    mine="$lock.$$"
    printf '%s\n' "$$" > "$mine" || die "could not prepare the store lock $lock; nothing was stored or written"
    if ln "$mine" "$lock" 2>/dev/null; then
        rm -f "$mine"
        lock_held=1
        return 0
    fi
    rm -f "$mine"
    holder="$(cat "$lock" 2>/dev/null || true)"
    if [ -n "$holder" ] && kill -0 "$holder" 2>/dev/null; then
        die "another write-portal-psk run (pid $holder) holds $lock; nothing was stored or written"
    fi
    die "the store lock $lock is held by pid ${holder:-<none>}, which is not running; remove it by hand once no other write-portal-psk run is active (nothing was stored or written)"
}
trap 'rm -rf "$work"; rm -f "$lock.$$"; release_lock' EXIT

# shellcheck source=./lib.sh
. "$SCRIPT_DIR/lib.sh"

# One port and one board for the whole run: the full MAC read here names the store entry,
# and every write below first checks that the pinned port still answers with it. The short
# device id (the SSID suffix) is for display only, because two boards can share it.
if [ "$dry_run" = "1" ]; then
    device_id="${PORTAL_PSK_DEVICE_ID:-rgb-clock-xxxx}"
    board_key="${PORTAL_PSK_MAC:-xx:xx:xx:xx:xx:xx}"
else
    pin_board \
        || die "could not pin one board (espflash board-info failed or no unique port); is the board attached and not held by a monitor?"
    device_id="$("$SCRIPT_DIR/device-id.sh" "$PINNED_MAC")" \
        || die "could not derive the device id from the board's MAC"
    board_key="$(printf '%s' "$PINNED_MAC" | tr 'A-F' 'a-f')"
fi

# require_same_board <what>: stop before <what> when the board on the pinned port changed.
require_same_board() {
    same_board \
        || die "the board on $ESPFLASH_PORT is no longer $device_id; stopped before $1"
}

if [ "$tier" = idf ]; then
    if [ "$dry_run" = "1" ]; then
        printf '[dry-run] would read the partition table at 0x8000 and require portal_psk in it\n'
    else
        "$SCRIPT_DIR/espflash.sh" --require-port read-flash 0x8000 0xc00 "$work/table.bin" >&2 \
            || die "could not read the partition table at 0x8000; nothing was stored or written"
        ESPFLASH_SKIP_UPDATE_CHECK=true espflash partition-table --to-csv -o "$work/table.csv" "$work/table.bin" >/dev/null 2>&1 \
            || die "the board has no readable partition table; run just write-partition-table first (nothing was stored or written)"
        board_off="$(awk -F, '{ n = $1; gsub(/[[:space:]]/, "", n); if (n == "portal_psk") { o = $4; gsub(/[[:space:]]/, "", o); print o; exit } }' "$work/table.csv")"
        [ -n "$board_off" ] \
            || die "the board's partition table has no portal_psk; run just write-partition-table first (nothing was stored or written)"
        [ "$((board_off))" -eq "$((offset))" ] \
            || die "the board's portal_psk is at $board_off, not $offset; run just write-partition-table first (nothing was stored or written)"
    fi
fi

host="$("$SCRIPT_DIR/host-target.sh")"
cargo build -q -p clock-pure --example psk_record --target "$host" \
    || die "the psk_record encoder did not build; nothing was stored or written"
encoder="${CARGO_TARGET_DIR:-target}/$host/debug/examples/psk_record"
[ -x "$encoder" ] || die "the psk_record encoder is missing at $encoder"

# 24 alphanumeric characters, about 143 bits. The source is bounded to 512 bytes, which
# yields roughly 124 usable characters, so the length check guards against a bad source
# rather than being a retry loop.
raw="$(head -c 512 /dev/urandom | LC_ALL=C tr -dc 'A-Za-z0-9')"
[ "${#raw}" -ge 24 ] || die "the random source gave ${#raw} usable characters; nothing was stored or written"
psk="${raw:0:24}"
unset raw

sector="$work/psk-record.bin"
printf '%s' "$psk" | "$encoder" > "$sector" \
    || die "the encoder refused the generated password; nothing was stored or written"
[ "$(wc -c < "$sector" | tr -d ' ')" -eq 4096 ] || die "the encoder did not produce a 4096-byte sector"
[ "$(head -c 4 "$sector")" = "RCPK" ] || die "the encoder sector has no RCPK magic"

key="[\"$board_key\"][\"ap_password\"]"
pending_key="[\"$board_key\"][\"pending_password\"]"
id_key="[\"$board_key\"][\"device_id\"]"

# store_value <key> <password>: set one store entry from stdin and read it back.
store_value() {
    printf '"%s"' "$2" | sops set --value-stdin "$store" "$1" >/dev/null || return 1
    local stored
    stored="$(sops decrypt --extract "$1" "$store")" || return 1
    [ "$stored" = "$2" ]
}

# board_sector <file>: read the board's portal_psk sector.
board_sector() {
    "$SCRIPT_DIR/espflash.sh" --require-port read-flash "$offset" 0x1000 "$1" >&2
}

if [ "$dry_run" = "1" ]; then
    if [ ! -f "$store" ]; then
        printf '[dry-run] would create %s as an empty encrypted store (sops --encrypt --in-place)\n' "$store"
    fi
    printf '[dry-run] would reconcile a leftover %q with the board sector at %s\n' "$pending_key" "$offset"
    printf '[dry-run] would run: sops set --value-stdin %s %q (password on stdin, never on the command line)\n' "$store" "$pending_key"
else
    take_lock
    # The store must be a private regular file: a symlink could point the encrypted
    # store anywhere, and an existing store may predate the umask this script sets.
    if [ -L "$store" ]; then
        die "$store is a symlink; refusing to use it (nothing was stored or written)"
    fi
    if [ -e "$store" ] && [ ! -f "$store" ]; then
        die "$store is not a regular file; refusing to use it (nothing was stored or written)"
    fi
    if [ -f "$store" ]; then
        chmod 600 "$store" || die "could not make $store private (chmod 600); nothing was stored or written"
    fi
    if [ ! -f "$store" ]; then
        printf '{}\n' > "$store"
        sops --encrypt --in-place "$store" >/dev/null \
            || die "could not create the encrypted store $store; nothing was written to the board"
    fi

    # A pending password left by an interrupted run is either on the board or nowhere.
    if leftover="$(sops decrypt --extract "$pending_key" "$store" 2>/dev/null)"; then
        require_same_board "reconciling the earlier run's pending password; nothing was changed"
        board_sector "$work/board-before.bin" \
            || die "a pending password from an earlier run is on file, but the board sector could not be read; nothing was changed"
        printf '%s' "$leftover" | "$encoder" > "$work/leftover.bin" \
            || die "the pending password from an earlier run does not encode; nothing was changed"
        if cmp -s "$work/leftover.bin" "$work/board-before.bin"; then
            store_value "$key" "$leftover" \
                || die "could not promote the earlier run's password, which the board holds; it stays on file as pending_password"
            printf 'An earlier run had written its password to the board; it is now the stored ap_password.\n'
        else
            printf 'An earlier run did not reach the board; its pending password is dropped.\n'
        fi
        sops unset "$store" "$pending_key" >/dev/null \
            || die "could not drop the earlier run's pending password from $store; nothing was written to the board"
    fi
    unset leftover

    store_value "$id_key" "$device_id" \
        || die "could not record the device id $device_id in $store; nothing was written to the board"
    store_value "$pending_key" "$psk" \
        || die "could not store the password in $store; nothing was written to the board"
fi

if [ "$dry_run" != "1" ]; then
    require_same_board "the write; the new password stays on file as pending_password and the next run drops it"
fi
run "$SCRIPT_DIR/espflash.sh" --require-port write-bin "$offset" "$sector" \
    || die "the write to $offset failed; the board holds its previous password (ap_password) or none, and the new one stays on file as pending_password until the next run"

if [ "$dry_run" = "1" ]; then
    printf '[dry-run] would read %s back, compare it with the record, then move the password from %q to %q\n' \
        "$offset" "$pending_key" "$key"
    printf '[dry-run] nothing was stored or written; the board and %s are untouched\n' "$store"
    exit 0
fi

board_sector "$work/board-after.bin" \
    || die "the sector at $offset could not be read back; the new password stays on file as pending_password and the next run reconciles it"
cmp -s "$sector" "$work/board-after.bin" \
    || die "the sector read back from $offset differs from the record; the previous password stays as ap_password and the new one as pending_password until the next run"

require_same_board "storing the password as ap_password; it stays on file as pending_password and the next run reconciles it"
store_value "$key" "$psk" \
    || die "the board holds the new password, but it could not be stored as ap_password; it stays on file as pending_password and the next run promotes it"
sops unset "$store" "$pending_key" >/dev/null \
    || die "the new password is stored as ap_password, but pending_password could not be removed from $store; the next run drops it"

printf 'Portal PSK for %s (MAC %s) written at %s, read back and stored in %s; it replaces any earlier password for this board.\n' \
    "$device_id" "$board_key" "$offset" "$store"
