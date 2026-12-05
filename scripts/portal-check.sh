#!/usr/bin/env bash
set -euo pipefail
# portal-check.sh — evidence for the WPA2 provisioning portal of one clock, from this machine.
#
#   refusal <clock>            try to join the clock's access point with a wrong passphrase;
#                              passes when the join is refused. The stored PSK is never read.
#   ap <clock>                 run while joined (after `just portal-open`): record the security
#                              mode of the joined network, save the portal page and /status, and
#                              count the password inputs that carry a value.
#   secrets <clock> <file>...  count the clock's portal PSK in the files, in raw, HTML-escaped,
#                              URL-encoded, hex and base64 form. Prints counts only: the PSK goes
#                              from sops to python over stdin, never argv, never a file.
#
# The clock is named by its device id (rgb-clock-abcd) or the id's last four characters;
# `secrets` also takes the MAC, which it needs when two boards on file share a device id.
# `secrets` exits 0 when the PSK is absent, 1 when it was found and 2 when it could not check.
# `refusal` and `ap` are macOS only and write their record to PORTAL_CHECK_DIR.
#
# Usage: scripts/portal-check.sh <refusal|ap|secrets> <clock> [file...]
#   PORTAL_CHECK_DIR     where the records go (default tmp/portal-check)
#   PORTAL_SSID          the access point name, when it is not Rustyfarian-<last four of the id>
#   PORTAL_URL           the portal address (default http://192.168.4.1)
#   PORTAL_WIFI_DEVICE   the Wi-Fi device on macOS (default: the hardware port "Wi-Fi")
#   PORTAL_PSK_STORE     the store path (default shared-secrets/portal-psk.yaml)

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
out_dir="${PORTAL_CHECK_DIR:-$ROOT_DIR/tmp/portal-check}"
store="${PORTAL_PSK_STORE:-$ROOT_DIR/shared-secrets/portal-psk.yaml}"
url="${PORTAL_URL:-http://192.168.4.1}"

die() { printf 'portal-check: %s\n' "$*" >&2; exit 2; }

mode="${1:-}"
clock="$(printf '%s' "${2:-}" | tr 'A-F' 'a-f')"
case "$mode" in
    refusal|ap|secrets) ;;
    *) die "usage: portal-check.sh <refusal|ap|secrets> <clock> [file...]" ;;
esac
want_mac=""
if printf '%s' "$clock" | grep -Eq '^[0-9a-f]{2}(:[0-9a-f]{2}){5}$'; then
    # A MAC names one store entry; only `secrets` reads the store.
    [ "$mode" = secrets ] || die "$mode takes the device id (rgb-clock-xxxx) or its last four characters, not a MAC"
    want_mac="$clock"
    suffix="0000"
else
    suffix="${clock#rgb-clock-}"
    printf '%s' "$suffix" | grep -Eq '^[0-9a-f]{4}$' \
        || die "name the clock by its device id (rgb-clock-xxxx) or the id's last four characters"
fi
device_id="rgb-clock-$suffix"
ssid="${PORTAL_SSID:-Rustyfarian-$(printf '%s' "$suffix" | tr 'a-f' 'A-F')}"
shift 2

wifi_device() {
    [ "$(uname -s)" = "Darwin" ] || die "$mode is macOS only"
    local wifi
    wifi="${PORTAL_WIFI_DEVICE:-$(networksetup -listallhardwareports | awk '/^Hardware Port: Wi-Fi$/ { getline; print $2; exit }')}"
    [ -n "$wifi" ] || die "no Wi-Fi device found; set PORTAL_WIFI_DEVICE"
    printf '%s' "$wifi"
}

case "$mode" in
    refusal)
        wifi="$(wifi_device)"
        mkdir -p "$out_dir"
        {
            printf 'date: %s\nssid: %s\nattempt: WPA2 passphrase "not-the-portal-psk-0000" (wrong on purpose)\n' \
                "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$ssid"
            # networksetup exits 0 on a failed join and reports it on stdout.
            out="$(networksetup -setairportnetwork "$wifi" "$ssid" "not-the-portal-psk-0000" 2>&1 || true)"
            printf 'networksetup answer: %s\n' "${out:-<empty, which means joined>}"
            sleep 3
            if curl -s --max-time 3 -o /dev/null "$url/"; then
                printf 'portal reachable: yes\nRESULT: FAIL, the join without the PSK worked\n'
            elif printf '%s' "$out" | grep -q 'Failed to join'; then
                printf 'portal reachable: no\nRESULT: PASS, the join was refused\n'
            elif [ -n "$out" ]; then
                # "Could not find network" is no refusal: the access point was not tried at all.
                printf 'portal reachable: no\nRESULT: UNCLEAR, the access point was not tried (wrong name, out of range or not up)\n'
            else
                printf 'portal reachable: no\nRESULT: UNCLEAR, no refusal reported but no portal either\n'
            fi
        } | tee "$out_dir/refusal-$device_id.txt"
        grep -q '^RESULT: PASS' "$out_dir/refusal-$device_id.txt"
        ;;
    ap)
        wifi="$(wifi_device)"
        mkdir -p "$out_dir"
        {
            printf 'date: %s\nexpected ssid: %s\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$ssid"
            printf 'networksetup: %s\n' "$(networksetup -getairportnetwork "$wifi" 2>&1)"
            printf 'address on %s: %s\n' "$wifi" "$(ipconfig getifaddr "$wifi" 2>/dev/null || echo none)"
            printf 'current network, from system_profiler:\n'
            system_profiler SPAirPortDataType 2>/dev/null \
                | awk '/Current Network Information:/ { on = 1 } /Other Local Wi-Fi Networks:/ { on = 0 } on' \
                | grep -E 'Current Network Information|PHY Mode|Channel|Network Type|Security' | sed 's/^ */  /' || true
        } | tee "$out_dir/ap-$device_id.txt"
        page="$out_dir/portal-root-$device_id.html"
        if curl -sS --max-time 10 -o "$page" -w 'GET /        HTTP %{http_code}, %{size_download} bytes\n' "$url/"; then
            curl -sS --max-time 10 -o "$out_dir/portal-status-$device_id.json" \
                -w 'GET /status  HTTP %{http_code}, %{size_download} bytes\n' "$url/status" || true
            printf 'Password inputs with a value in the HTML (expect 0): %s\n' \
                "$(grep -o '<input[^>]*type="password"[^>]*>' "$page" | grep -c ' value="[^"]' || true)"
        else
            printf 'The page could not be fetched from this terminal (web filter or the macOS Local Network permission).\n'
            printf 'Save the page from the browser as %s and pass it to the secrets check.\n' "$page"
        fi
        ;;
    secrets)
        [ $# -ge 1 ] || die "secrets needs at least one file"
        for f in "$@"; do [ -f "$f" ] || die "$f is not a file"; done
        command -v sops >/dev/null 2>&1 || die "sops not found"
        [ -f "$store" ] || die "$store is missing; run just write-portal-psk for the board first"
        # The store keeps MACs and device ids in the clear: one "<mac> <device-id>" line per clock.
        entries="$(awk '
            /^[0-9a-f][0-9a-f](:[0-9a-f][0-9a-f]){5}:[[:space:]]*$/ { mac = $1; sub(/:$/, "", mac); next }
            /^[^[:space:]]/ { mac = "" }
            mac != "" && $1 == "device_id:" { print mac, $2 }
        ' "$store")"
        if [ -n "$want_mac" ]; then
            match="$(printf '%s\n' "$entries" | awk -v w="$want_mac" '$1 == w')"
            [ -n "$match" ] || { printf 'portal-check: %s is not in %s\n' "$want_mac" "$store" >&2; exit 2; }
        else
            match="$(printf '%s\n' "$entries" | awk -v w="$device_id" '$2 == w')"
            [ -n "$match" ] || { printf 'portal-check: %s is not in %s\n' "$device_id" "$store" >&2; exit 2; }
            # Two boards can share a device id; counting the wrong board's PSK would pass for nothing.
            [ "$(printf '%s\n' "$match" | wc -l | tr -d ' ')" = "1" ] \
                || { printf 'portal-check: %s matches several clocks; use the MAC: %s\n' "$device_id" "$(printf '%s\n' "$match" | awk '{ printf "%s ", $1 }')" >&2; exit 2; }
        fi
        mac="${match%% *}"
        device_id="${match#* }"
        printf 'clock: %s (MAC %s)\n' "$device_id" "$mac"
        # The statuses of both sides are kept apart: a failing sops must not look like "PSK found".
        set +e
        sops decrypt --extract "[\"$mac\"][\"ap_password\"]" "$store" | python3 -I -c '
import sys, html, re, urllib.parse, base64
psk = sys.stdin.buffer.read().rstrip(b"\r\n")
if len(psk) < 8:
    sys.exit(2)
text = psk.decode("utf-8", "replace")
forms = {
    "raw": psk,
    "html-escaped": html.escape(text, quote=True).encode(),
    "url-encoded": urllib.parse.quote(text, safe="").encode(),
    "url-plus": urllib.parse.quote_plus(text).encode(),
    "hex-lower": psk.hex().encode(),
    "hex-upper": psk.hex().upper().encode(),
    "bytes-decimal": ", ".join(str(b) for b in psk).encode(),
}
# base64 of the PSK inside longer data depends on where it starts in the 3-byte grouping:
# for each of the three offsets, take the characters that only the PSK bytes decide.
for k in range(3):
    enc = base64.b64encode(b"\0" * k + psk)
    first = (k * 8 + 5) // 6
    last = (k + len(psk)) * 8 // 6
    forms["base64-%d" % k] = enc[first:last]
def count(data):
    return {name: data.count(form) for name, form in forms.items()}
# Control: every form must be found in a buffer that holds the PSK that way.
samples = [psk, html.escape(text, quote=True).encode(), urllib.parse.quote(text, safe="").encode(),
           urllib.parse.quote_plus(text).encode(), psk.hex().encode(), psk.hex().upper().encode(),
           repr(list(psk)).encode()] + [base64.b64encode(b"x" * k + psk + b"tail") for k in range(3)]
control = count(b"\n".join(samples))
if not all(control.values()):
    print("portal-check: the control did not detect the PSK in every form; the count would prove nothing", file=sys.stderr)
    sys.exit(2)
print("control: the PSK is detected in all %d forms" % len(forms))
total = 0
for path in sys.argv[1:]:
    data = open(path, "rb").read()
    hits = count(data)
    n = sum(hits.values())
    total += n
    found = "" if n == 0 else " (" + ", ".join(k for k, v in hits.items() if v) + ")"
    long_hex = len(re.findall(rb"(?<![0-9A-Fa-f])[0-9A-Fa-f]{32,}(?![0-9A-Fa-f])", data))
    print(f"{path}: {len(data)} bytes, PSK occurrences {n}{found}, runs of 32 or more hex characters {long_hex}")
print("RESULT: PASS, the PSK is absent" if total == 0 else "RESULT: FAIL, the PSK was found")
sys.exit(0 if total == 0 else 1)
' "$@"
        statuses=("${PIPESTATUS[@]}")
        set -e
        if [ "${statuses[0]}" -ne 0 ]; then
            printf 'portal-check: could not read the portal password of %s from %s (sops exit %s); nothing was checked\n' "$device_id" "$store" "${statuses[0]}" >&2
            exit 2
        fi
        if [ "${statuses[1]}" -eq 2 ]; then
            printf 'portal-check: the check could not run (an empty or short PSK from the store, or a failed control); nothing was checked\n' >&2
        fi
        exit "${statuses[1]}"
        ;;
esac
