#!/usr/bin/env bash
# Creates the realm of Calada in FerrisKey, with the clients of the console and of psql. It creates no account,
# and can be run again.
# Needs curl, jq, and FERRISKEY_URL, CONSOLE_ORIGIN and FERRISKEY_ADMIN_PASSWORD.
set -euo pipefail

: "${FERRISKEY_URL:?}" "${CONSOLE_ORIGIN:?}" "${FERRISKEY_ADMIN_PASSWORD:?}"
REALM=${REALM:-calada}
AUDIENCE=${AUDIENCE:-calada-api}

token=$(curl -fsS "$FERRISKEY_URL/realms/master/protocol/openid-connect/token" \
  -d grant_type=password -d client_id=admin-cli \
  --data-urlencode "username=${FERRISKEY_ADMIN_USER:-admin}" --data-urlencode "password=$FERRISKEY_ADMIN_PASSWORD" | jq -r .access_token)

admin() { # admin <method> <path> [json]
  local answer
  answer=$(curl -sS --fail-with-body -X "$1" "$FERRISKEY_URL$2" -H "Authorization: Bearer $token" \
    -H 'Content-Type: application/json' ${3:+-d "$3"}) || { echo "$1 $2: $answer" >&2; return 1; }
  printf '%s' "$answer"
}
items() { jq -c '(if type == "array" then . else .data end)[]'; }
id_of() { # id_of <path> <field> <value>
  admin GET "$1" | items | jq -r --arg v "$3" "select(.$2 == \$v) | .id" | head -1
}

admin GET "/realms/$REALM" >/dev/null 2>&1 || admin POST /realms "$(jq -n --arg n "$REALM" '{name: $n}')" >/dev/null

console=$(id_of "/realms/$REALM/clients" client_id calada-console)
if [[ -z $console ]]; then
  admin POST "/realms/$REALM/clients" '{
    "client_id": "calada-console", "name": "Calada console", "client_type": "public", "protocol": "openid-connect",
    "public_client": true, "service_account_enabled": false, "direct_access_grants_enabled": false, "enabled": true
  }' >/dev/null
  console=$(id_of "/realms/$REALM/clients" client_id calada-console)
  admin POST "/realms/$REALM/clients/$console/redirects" \
    "$(jq -n --arg v "$CONSOLE_ORIGIN/callback" '{value: $v, enabled: true}')" >/dev/null
fi

scope=$(id_of "/realms/$REALM/client-scopes" name "$AUDIENCE")
if [[ -z $scope ]]; then
  admin POST "/realms/$REALM/client-scopes" \
    "$(jq -n --arg n "$AUDIENCE" '{name: $n, protocol: "openid-connect", is_default: false}')" >/dev/null
  scope=$(id_of "/realms/$REALM/client-scopes" name "$AUDIENCE")
  admin POST "/realms/$REALM/client-scopes/$scope/protocol-mappers" "$(jq -n --arg a "$AUDIENCE" \
    '{name: "audience", mapper_type: "oidc-audience-mapper", config: {"included.client.audience": $a, "access.token.claim": "true"}}')" >/dev/null
fi
if [[ -z $(id_of "/realms/$REALM/clients/$console/client-scopes" name "$AUDIENCE") ]]; then
  admin PUT "/realms/$REALM/clients/$console/default-client-scopes/$scope" >/dev/null
fi

psql=$(id_of "/realms/$REALM/clients" client_id psql)
if [[ -z $psql ]]; then
  admin POST "/realms/$REALM/clients" '{
    "client_id": "psql", "name": "psql", "client_type": "public", "protocol": "openid-connect",
    "public_client": true, "service_account_enabled": false, "direct_access_grants_enabled": false,
    "oauth_device_code_grant_enabled": true, "enabled": true
  }' >/dev/null
  psql=$(id_of "/realms/$REALM/clients" client_id psql)
fi

# Never give this scope to the console: a client that has it can open the databases of whoever signs in.
granit=$(id_of "/realms/$REALM/client-scopes" name granit)
if [[ -z $granit ]]; then
  admin POST "/realms/$REALM/client-scopes" '{"name": "granit", "protocol": "openid-connect", "is_default": false}' >/dev/null
  granit=$(id_of "/realms/$REALM/client-scopes" name granit)
  admin POST "/realms/$REALM/client-scopes/$granit/protocol-mappers" \
    '{"name": "audience", "mapper_type": "oidc-audience-mapper", "config": {"included.client.audience": "granit", "access.token.claim": "true"}}' >/dev/null
  admin POST "/realms/$REALM/client-scopes/$granit/protocol-mappers" \
    '{"name": "groups", "mapper_type": "oidc-group-membership-mapper", "config": {"claim.name": "groups", "prefix.org": "true", "access.token.claim": "true"}}' >/dev/null
fi
if [[ -z $(id_of "/realms/$REALM/clients/$psql/client-scopes" name granit) ]]; then
  admin PUT "/realms/$REALM/clients/$psql/default-client-scopes/$granit" >/dev/null
fi
