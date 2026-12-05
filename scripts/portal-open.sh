#!/usr/bin/env bash
set -euo pipefail
# portal-open.sh — join a clock's provisioning access point from this machine.
#
# Looks the clock up in the encrypted PSK store (shared-secrets/portal-psk.yaml), joins
# its `Rustyfarian-XXXX` access point with the stored password and waits until the
# portal answers. `just portal-submit` then fills in the form.
#
# The clock is named by its device id (rgb-clock-abcd), the id's last four characters
# (abcd) or its MAC; with one clock in the store the argument can be left out. The
# board is never touched over USB: reading it would reset it and close a portal that
# was opened with the BOOT button.
#
# The access point must already be up (amber pulse): a clock without stored settings
# opens it by itself, any other after RESET and a short BOOT press.
#
# The operating system's Wi-Fi tool takes the password as an argument, so it shows in
# the local process list for a moment. It is never printed or written to a file.
#
# Usage: scripts/portal-open.sh [device-id | mac4 | mac]
#   PORTAL_SSID          the access point name, when it is not Rustyfarian-<last four of the id>
#   PORTAL_WIFI_DEVICE   the Wi-Fi device on macOS (default: the hardware port "Wi-Fi")
#   PORTAL_PSK_STORE     the store path (default shared-secrets/portal-psk.yaml)

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
store="${PORTAL_PSK_STORE:-$ROOT_DIR/shared-secrets/portal-psk.yaml}"
url="${PORTAL_URL:-http://192.168.4.1}"
want="$(printf '%s' "${1:-}" | tr 'A-F' 'a-f')"

die() { printf 'portal-open: %s\n' "$*" >&2; exit 1; }

command -v sops >/dev/null 2>&1 || die "sops not found"
[ -f "$store" ] || die "$store is missing; run just write-portal-psk for the board first"

# The store keeps MACs and device ids in the clear: one "<mac> <device-id>" line per clock.
entries="$(awk '
    /^[0-9a-f][0-9a-f](:[0-9a-f][0-9a-f]){5}:[[:space:]]*$/ { mac = $1; sub(/:$/, "", mac); next }
    /^[^[:space:]]/ { mac = "" }
    mac != "" && $1 == "device_id:" { print mac, $2 }
' "$store")"
[ -n "$entries" ] || die "$store lists no clock"

if [ -z "$want" ]; then
    [ "$(printf '%s\n' "$entries" | wc -l | tr -d ' ')" = "1" ] \
        || die "several clocks are on file; name one: $(printf '%s\n' "$entries" | awk '{ printf "%s ", $2 }')"
    match="$entries"
else
    match="$(printf '%s\n' "$entries" | awk -v w="$want" '$1 == w || $2 == w || $2 == "rgb-clock-" w')"
    [ -n "$match" ] || die "no clock \"$want\" on file; known: $(printf '%s\n' "$entries" | awk '{ printf "%s ", $2 }')"
    [ "$(printf '%s\n' "$match" | wc -l | tr -d ' ')" = "1" ] \
        || die "\"$want\" matches several clocks; use the MAC: $(printf '%s\n' "$match" | awk '{ printf "%s ", $1 }')"
fi
mac="${match%% *}"
device_id="${match#* }"
suffix="$(printf '%s' "${device_id##*-}" | tr 'a-f' 'A-F')"
ssid="${PORTAL_SSID:-Rustyfarian-$suffix}"

psk="$(sops decrypt --extract "[\"$mac\"][\"ap_password\"]" "$store")" \
    || die "could not read the portal password of $device_id from $store"
[ -n "$psk" ] || die "the portal password of $device_id is empty in $store"

printf 'Joining %s (%s, MAC %s)...\n' "$ssid" "$device_id" "$mac"
case "$(uname -s)" in
    Darwin)
        wifi="${PORTAL_WIFI_DEVICE:-$(networksetup -listallhardwareports | awk '/^Hardware Port: Wi-Fi$/ { getline; print $2; exit }')}"
        [ -n "$wifi" ] || die "no Wi-Fi device found; set PORTAL_WIFI_DEVICE"
        # networksetup exits 0 on a failed join and reports it on stdout.
        out="$(networksetup -setairportnetwork "$wifi" "$ssid" "$psk" 2>&1)" || die "networksetup failed: $out"
        [ -z "$out" ] || die "could not join $ssid: $out (is the access point up? amber pulse; RESET, then a short BOOT press)"
        ;;
    Linux)
        command -v nmcli >/dev/null 2>&1 || die "nmcli not found; join $ssid by hand"
        nmcli --wait 20 device wifi connect "$ssid" password "$psk" >/dev/null \
            || die "could not join $ssid (is the access point up? amber pulse; RESET, then a short BOOT press)"
        ;;
    *)
        die "joining a Wi-Fi network is not supported on $(uname -s); join $ssid by hand"
        ;;
esac
unset psk

# The address arrives a moment after the join.
tries=0
until curl -s --max-time 2 -o /dev/null "$url/"; do
    tries=$((tries + 1))
    [ "$tries" -lt 15 ] || die "joined $ssid, but the portal at $url does not answer"
    sleep 1
done
printf 'Portal of %s is open at %s. Next: just portal-submit\n' "$device_id" "$url"
