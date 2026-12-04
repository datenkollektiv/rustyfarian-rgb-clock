#!/usr/bin/env bash
set -euo pipefail
# portal-submit.sh — fill in a clock's provisioning portal from this machine with curl.
#
# Run it while this machine is joined to the clock's `Rustyfarian-XXXX` access point.
# The script fetches the form, keeps every non-secret value the portal prefills, and
# posts the form with the values below. The portal never prefills a password, and a
# blank Wi-Fi password means an open network, so the secrets are needed on every run.
#
# Non-secret fields: the prefilled value, unless one of these is set:
#   PORTAL_WIFI_SSID, PORTAL_MQTT_URI (mqtt://host:port), PORTAL_MQTT_USER,
#   PORTAL_MQTT_CLIENT, PORTAL_OTA_URL, PORTAL_DEV_NAME
# Secrets: asked for without echo, unless set in the environment (e.g. from a password
# manager): PORTAL_WIFI_PASS, PORTAL_MQTT_PASS, and PORTAL_DDI_TOKEN when the form has
# a `ddi_token` field (the `ddi-lab` image).
#
# No secret is passed as an argument, printed, or written to a file: curl reads the
# form body as a config from stdin.
#
# Usage: scripts/portal-submit.sh [portal-url]   (default http://192.168.4.1)

url="${1:-${PORTAL_URL:-http://192.168.4.1}}"
url="${url%/}"

die() { printf 'portal-submit: %s\n' "$*" >&2; exit 1; }

command -v curl >/dev/null 2>&1 || die "curl not found"

page="$(curl -sS --max-time 10 "$url/")" \
    || die "cannot reach the portal at $url. Join the clock's Rustyfarian-XXXX access point first (just portal-open). If a browser on this machine shows the portal and this still fails at once, macOS is blocking the terminal: allow it under System Settings > Privacy & Security > Local Network, and close a captive-portal pop-up with Cancel > Use Without Internet"

# field_value <name>: the value attribute of the input with that name, entities decoded.
field_value() {
    printf '%s\n' "$page" \
        | sed -n "s/.*<input[^>]* name=\"$1\"[^>]* value=\"\\([^\"]*\\)\".*/\\1/p" \
        | head -1 \
        | sed -e 's/&lt;/</g' -e 's/&gt;/>/g' -e 's/&quot;/"/g' -e "s/&#39;/'/g" -e "s/&#x27;/'/g" -e 's/&amp;/\&/g'
}
has_field() { printf '%s\n' "$page" | grep -q "<input[^>]* name=\"$1\""; }

nonce="$(field_value _nonce)"
[ -n "$nonce" ] || die "the page at $url has no form nonce; is this the provisioning portal?"

wifi_ssid="${PORTAL_WIFI_SSID-$(field_value wifi_ssid)}"
mqtt_uri="${PORTAL_MQTT_URI-$(field_value mqtt_uri)}"
mqtt_user="${PORTAL_MQTT_USER-$(field_value mqtt_user)}"
mqtt_client="${PORTAL_MQTT_CLIENT-$(field_value mqtt_client)}"
ota_url="${PORTAL_OTA_URL-$(field_value ota_url)}"
dev_name="${PORTAL_DEV_NAME-$(field_value dev_name)}"

[ -n "$wifi_ssid" ] || die "no Wi-Fi network name: the portal prefills none, so set PORTAL_WIFI_SSID"
[ -n "$mqtt_uri" ] || die "no MQTT broker URI: the portal prefills none, so set PORTAL_MQTT_URI (mqtt://host:port)"

# ask <variable> <prompt>: read a secret without echo unless the variable is already set.
ask() {
    if [ -z "${!1+set}" ]; then
        [ -t 0 ] || die "$1 is not set and there is no terminal to ask on"
        read -r -s -p "$2: " "$1"
        printf '\n' >&2
    fi
}
ask PORTAL_WIFI_PASS "Wi-Fi password for \"$wifi_ssid\" (empty for an open network)"
ask PORTAL_MQTT_PASS "MQTT password for user \"$mqtt_user\" (empty for none)"
if has_field ddi_token; then
    ask PORTAL_DDI_TOKEN "DDI token (32 to 64 lowercase hex)"
fi

printf 'Submitting to %s: wifi_ssid="%s" mqtt_uri="%s" mqtt_user="%s" mqtt_client="%s" dev_name="%s"\n' \
    "$url" "$wifi_ssid" "$mqtt_uri" "$mqtt_user" "$mqtt_client" "$dev_name" >&2

# One curl config line per field; a config value is quoted, with `\` and `"` escaped.
field() {
    local value="$2"
    value="${value//\\/\\\\}"
    value="${value//\"/\\\"}"
    printf 'data-urlencode = "%s=%s"\n' "$1" "$value"
}
form() {
    field _nonce "$nonce"
    field wifi_ssid "$wifi_ssid"
    field wifi_pass "$PORTAL_WIFI_PASS"
    field mqtt_uri "$mqtt_uri"
    field mqtt_user "$mqtt_user"
    field mqtt_pass "$PORTAL_MQTT_PASS"
    field mqtt_client "$mqtt_client"
    if has_field ddi_token; then
        field ddi_token "$PORTAL_DDI_TOKEN"
    fi
    field ota_url "$ota_url"
    field dev_name "$dev_name"
}

response="$(form | curl -sS --max-time 20 -K - -o - -w '\n%{http_code}' "$url/save")" \
    || die "the POST to $url/save failed"
status="${response##*$'\n'}"
body="${response%$'\n'*}"

case "$status" in
    200)
        printf 'Saved: the clock restarts and joins "%s".\n' "$wifi_ssid"
        ;;
    400)
        printf 'portal-submit: the portal rejected the form (HTTP 400):\n' >&2
        # The error block sits between the heading and the form; print its text only.
        printf '%s\n' "$body" | sed -n '/<h1>/,/<form /p' | sed -e 's/<[^>]*>/ /g' -e 's/^ *//' | grep -v '^ *$' | sed 1d >&2 || true
        exit 1
        ;;
    403) die "the form nonce was refused (HTTP 403); the portal restarted in between, run the script again" ;;
    409) die "this portal session is already finished (HTTP 409); the clock is restarting" ;;
    *)   die "unexpected answer from the portal: HTTP $status" ;;
esac
