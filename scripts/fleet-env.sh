#!/usr/bin/env bash
set -euo pipefail
# fleet-env.sh — run a command with the fleet settings `rustyfarian-cli fleet` reads
# Usage: scripts/fleet-env.sh <secrets_env> <command...>
#
# Each setting comes from the environment when already exported there, otherwise from <secrets_env>,
# the SOPS-encrypted dotenv (`just secrets-edit`), decrypted in memory only:
#   FLEET_MGMT_USER      the Management API user
#   FLEET_MGMT_PASSWORD  its password; reaches the command through its environment, never argv
#   FLEET_MGMT_URL       optional, the Management API base URL (the CLI defaults to https://127.0.0.1:8081)
#   FLEET_ROOT_CERT      optional, the PEM file of the one trusted root (default: certs/fleet-root-r1.crt, git-ignored)
# <secrets_env> is decrypted only when the user or the password is missing. With neither found,
# the command still runs and the CLI asks on the terminal without echo.

secrets_env="${1:-}"
if [ $# -lt 2 ]; then
    printf 'Usage: %s <secrets_env> <command...>\n' "$0" >&2
    exit 2
fi
shift

if [ -z "${FLEET_MGMT_USER:-}" ] || [ -z "${FLEET_MGMT_PASSWORD:-}" ]; then
    if [ -f "$secrets_env" ]; then
        dec="$(sops -d "$secrets_env")"
        val() { printf '%s\n' "$dec" | sed -n "s/^$1=//p"; }
        [ -n "${FLEET_MGMT_USER:-}" ] || FLEET_MGMT_USER="$(val FLEET_MGMT_USER)"
        [ -n "${FLEET_MGMT_PASSWORD:-}" ] || FLEET_MGMT_PASSWORD="$(val FLEET_MGMT_PASSWORD)"
        [ -n "${FLEET_MGMT_URL:-}" ] || FLEET_MGMT_URL="$(val FLEET_MGMT_URL)"
        unset dec
    fi
fi

# The CLI wants both or neither; an empty value must not reach it as "set".
for key in FLEET_MGMT_USER FLEET_MGMT_PASSWORD FLEET_MGMT_URL; do
    if [ -n "${!key:-}" ]; then
        export "${key?}"
    else
        unset "$key"
    fi
done

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
export FLEET_ROOT_CERT="${FLEET_ROOT_CERT:-$SCRIPT_DIR/../certs/fleet-root-r1.crt}"

"$@"
