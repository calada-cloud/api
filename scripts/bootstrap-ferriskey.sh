#!/usr/bin/env bash
# Prepares the realm of a local FerrisKey, and creates sample accounts in it.
# For development only: every sample account has the password below.
set -euo pipefail
cd "$(dirname "$0")/.."

export FERRISKEY_URL=${FERRISKEY_URL:-http://localhost:4210}
export CONSOLE_ORIGIN=${CONSOLE_ORIGIN:-http://localhost:5173}
export FERRISKEY_ADMIN_PASSWORD=${FERRISKEY_ADMIN_PASSWORD:-admin}
export REALM=${REALM:-calada}
PASSWORD='Calada-Sample-2026!'

# shellcheck source=prepare-realm.sh
. scripts/prepare-realm.sh

# To get a token with a password, as in the README and tests/e2e.sh.
admin PATCH "/realms/$REALM/clients/$console" '{"direct_access_grants_enabled": true}' >/dev/null

while read -r username firstname lastname; do
  person=$(id_of "/realms/$REALM/users" username "$username")
  if [[ -z $person ]]; then
    admin POST "/realms/$REALM/users" "$(jq -n --arg u "$username" --arg f "$firstname" --arg l "$lastname" \
      '{username: $u, firstname: $f, lastname: $l, email: ($u + "@example.org"), email_verified: true}')" >/dev/null
    person=$(id_of "/realms/$REALM/users" username "$username")
  fi
  admin PUT "/realms/$REALM/users/$person/reset-password" \
    "$(jq -n --arg p "$PASSWORD" '{credential_type: "password", temporary: false, value: $p}')" >/dev/null
  echo "$username $person"
done <<'PEOPLE'
samira.benali Samira Benali
karim.haddad Karim Haddad
lea.martin Léa Martin
paul.girard Paul Girard
marc.lefort Marc Lefort
PEOPLE
