#!/usr/bin/env bash
# From an empty k3d cluster to a database that is online, created through the API.
# Needs docker, k3d, kubectl, curl, jq and openssl, and a k3d cluster named calada-e2e, or $K3D_CLUSTER.
# Builds the images, unless $API_IMAGE and $GRANIT_IMAGE name images that Docker already has.
set -euo pipefail
cd "$(dirname "$0")/.."
cnpg=1.31.0
granit=b0bd179105fe2105d4c33b2c20f86bba97b69c2b
k3d=${K3D_CLUSTER:-calada-e2e}
KUBECONFIG=$(k3d kubeconfig write "$k3d")
export KUBECONFIG
work=$(mktemp -d)
forwards=()

finish() {
  local code=$?
  if [[ $code != 0 ]]; then
    kubectl get pods,postgres,clusters.postgresql.cnpg.io -A -o wide || true
    kubectl -n calada logs deploy/calada-api --all-containers --tail 50 || true
    kubectl -n granit logs deploy/granit --tail 50 || true
  fi
  if [[ ${#forwards[@]} != 0 ]]; then
    kill "${forwards[@]}" || true
    wait "${forwards[@]}" || true
  fi 2>/dev/null
  rm -rf "$work"
}
trap finish EXIT

same() { # same <what> <expected> <actual>
  [[ $3 == "$2" ]] || { echo "FAIL $1: expected '$2', got '$3'"; exit 1; }
  echo "ok   $1"
}
all() { # all <pid>...: fails if one of them failed
  local pid
  for pid in "$@"; do wait "$pid"; done
}
image() { # image <name> <built image, or nothing> <context>
  if [[ -n $2 ]]; then docker tag "$2" "$1"; else docker build -t "$1" "$3"; fi
}
forward() { # forward <service> <local port>:<port>
  kubectl -n calada port-forward "svc/$1" "$2" >/dev/null &
  forwards+=($!)
  curl -s -o /dev/null --retry 30 --retry-delay 1 --retry-connrefused "http://localhost:${2%%:*}/health/live"
}

download() { # download <file> <url>: kubectl does not retry
  curl -fsSL --retry 5 --retry-all-errors --max-time 60 -o "$work/$1" "$2"
}

source=https://raw.githubusercontent.com/calada-cloud/granit/$granit
download cnpg.yaml "https://github.com/cloudnative-pg/cloudnative-pg/releases/download/v$cnpg/cnpg-$cnpg.yaml" & cnpg_file=$!
download postgres.yaml "$source/contract/postgres.yaml" & contract_file=$!
download deleted-service.yaml "$source/contract/deleted-service.yaml" & deleted_file=$!
download connect.py "$source/tests/connect.py" & connect_file=$!
download granit.yaml "$source/deploy/granit.yaml" & all $! $connect_file $cnpg_file $contract_file $deleted_file

image calada-api:dev "${API_IMAGE:-}" . & api=$!
image granit:dev "${GRANIT_IMAGE:-}" "https://github.com/calada-cloud/granit.git#$granit" & all $! $api
k3d image import calada-api:dev granit:dev --cluster "$k3d"
if docker run --rm --entrypoint sh calada-api:dev -c true 2>/dev/null; then echo "FAIL the image has a shell"; exit 1; fi
echo "ok   the image has no shell"

kubectl apply --server-side -f "$work/cnpg.yaml"
kubectl apply -f "$work/postgres.yaml" -f "$work/deleted-service.yaml"
kubectl create namespace calada
kubectl -n calada create configmap create-ferriskey --from-file=deploy/postgres/create-ferriskey.sql
kubectl apply -f tests/e2e/dependencies.yaml
kubectl wait --for condition=Established --timeout 60s crd postgreses.calada.cloud
kubectl -n cnpg-system rollout status deploy/cnpg-controller-manager --timeout 180s
kubectl apply -f "$work/granit.yaml"
kubectl -n calada rollout status deploy/ferriskey --timeout 180s

forward ferriskey 14210:3333
FERRISKEY_URL=http://localhost:14210 scripts/bootstrap-ferriskey.sh >"$work/people"
FERRISKEY_URL=http://localhost:14210 scripts/bootstrap-ferriskey.sh >"$work/people-again"
same "the realm is prepared twice with the same accounts" "$(<"$work/people")" "$(<"$work/people-again")"
admin=$(curl -fsS http://localhost:14210/realms/master/protocol/openid-connect/token -d grant_type=password \
  -d client_id=admin-cli -d username=admin -d password=admin | jq -r .access_token)
realm() { # realm <path> <jq filter on the answer> [curl options]
  curl -fsS "http://localhost:14210/realms/calada/$1" -H "Authorization: Bearer $admin" "${@:3}" \
    | jq -r "(if type == \"object\" then .data // . else . end) | $2"
}
has_granit() { realm "clients/$(realm clients ".[] | select(.client_id == \"$1\") | .id")/client-scopes" 'map(select(.name == "granit")) | length'; }
same "it has one psql client and one granit scope" "1 1" \
  "$(realm clients 'map(select(.client_id == "psql")) | length') $(realm client-scopes 'map(select(.name == "granit")) | length')"
same "psql has the granit scope, and the console does not" "1 0" "$(has_granit psql) $(has_granit calada-console)"
realm "clients/$(realm clients '.[] | select(.client_id == "psql") | .id')" .id -X PATCH -H 'Content-Type: application/json' \
  -d '{"direct_access_grants_enabled": true}' >/dev/null # The test has no browser to sign in with.
scripts/local-identity.sh ferriskey.calada.svc:3333
sub() { awk -v username="$1" '$1 == username { print $2 }' "$work/people"; }
sed -e "s/0*-0000-0000-0000-000000000001/$(sub karim.haddad)/" \
  -e "s/0*-0000-0000-0000-000000000002/$(sub lea.martin)/" \
  -e "s/0*-0000-0000-0000-000000000003/$(sub paul.girard)/" \
  -e "s/0*-0000-0000-0000-000000000004/$(sub samira.benali)/" examples/teams.yaml >"$work/teams.yaml"

issuer=https://identity.calada.svc:8443/realms/calada
kubectl -n calada get secret identity-tls -o 'jsonpath={.data.tls\.crt}' | base64 -d >"$work/authority.pem"
kubectl -n calada create secret generic calada-api --from-literal=DATABASE_URL=postgres://calada:calada@postgres/calada
kubectl -n calada create configmap calada-api --from-literal="AUTH_ISSUER=$issuer" --from-file="AUTH_CA=$work/authority.pem" \
  --from-literal="INFRA_TEAM=$(sub marc.lefort)" --from-literal=ALLOWED_ORIGINS=http://localhost:5173
kubectl apply -f deploy/calada-api.yaml
kubectl -n calada rollout status deploy/calada-api --timeout 120s
kubectl -n calada create configmap teams --from-file="$work/teams.yaml"
kubectl apply -f tests/e2e/import.yaml
kubectl -n calada wait --for condition=Complete --timeout 60s job/import
forward calada-api 14200:80
forward identity 14443:8443

token() { # token <username> [client]: FerrisKey puts the host of the request in `iss`
  curl -fsS "$issuer/protocol/openid-connect/token" \
    --connect-to identity.calada.svc:8443:localhost:14443 --cacert "$work/authority.pem" \
    -d grant_type=password -d "client_id=${2:-calada-console}" -d "username=$1" \
    --data-urlencode 'password=Calada-Sample-2026!' | jq -r .access_token
}
call() { # call <token> <path> [json, or nothing] [method]: prints the status, then the body
  curl -sS -o "$work/body" -w '%{http_code} ' "http://localhost:14200/api/v1$2" -H "Authorization: Bearer $1" ${3:+-d "$3"} ${4:+-X "$4"}
  cat "$work/body"
}
status() { echo "${1%% *}"; }
body() { jq -r "$2" <<<"${1#* }"; }
database() { # database <name> <cpu> <memory>
  jq -cn --arg name "$1" --arg cpu "$2" --arg memory "$3" '{kind: "database", name: $name, version: "18",
    resources: {cpu: $cpu, memory: $memory, storage: "1Gi"}}'
}
karim=$(token karim.haddad)
lea=$(token lea.martin)
samira=$(token samira.benali)
marc=$(token marc.lefort)

same "nobody enters without a token" 401 "$(status "$(call none /session)")"
same "Léa signs in with FerrisKey, behind a private authority" "Léa Martin" "$(body "$(call "$lea" /session)" .person.name)"
same "Karim creates a project" 201 "$(status "$(call "$karim" /projects '{"organization": "exemple", "name": "Boutique été"}')")"
same "Léa does not see it yet" 404 "$(status "$(call "$lea" /projects/boutique-ete)")"
same "Karim makes Léa a developer" 204 \
  "$(status "$(call "$karim" "/projects/boutique-ete/people/$(sub lea.martin)" '{"role": "developer"}' PUT)")"
same "its namespace has the label of Calada" boutique-ete \
  "$(kubectl get namespaces -l calada.cloud/project -o 'jsonpath={.items[*].metadata.name}')"

services=/projects/boutique-ete/services
created=$(call "$lea" $services "$(database boutique-db 250m 512Mi)")
same "Léa creates a database" "201 starting" "$(status "$created") $(body "$created" .availability)"
refused=$(call "$lea" $services "$(database stock-db 2 1Gi)")
same "a database over the quota is refused" "409 quota_exceeded 250m" \
  "$(status "$refused") $(body "$refused" '.code + " " + .details.quota.missing.cpu')"
larger='{"limit": {"cpu": "4", "memory": "8Gi", "storage": "40Gi"}}'
answer=$(call "$karim" /projects/boutique-ete/quota "$larger" PUT)
same "Karim gives the project a larger quota" "200 4 250m" \
  "$(status "$answer") $(body "$answer" '.limit.cpu + " " + .used.cpu')"
same "Samira does not see the project" 404 "$(status "$(call "$samira" $services)")"
audit="select string_agg(concat_ws(' ', service_name, outcome, error->>'code'), ', ' order by at)
  from audit.entries where action = 'service.create'"
same "the audit log has both" "boutique-db allowed, stock-db refused quota_exceeded" \
  "$(kubectl -n calada exec deploy/postgres -- psql -U calada -Atc "$audit")"

account=system:serviceaccount:calada:calada-api
for action in "get secrets" "list secrets" "delete namespaces" "patch namespaces" "delete pods" "delete persistentvolumeclaims" "patch nodes"; do
  # shellcheck disable=SC2086
  same "the API cannot $action" no "$(kubectl auth can-i $action --all-namespaces --as "$account" 2>/dev/null || true)"
done

online() { # online: waits until boutique-db is online, and keeps the last answer in $seen
  for _ in {1..150}; do
    seen=$(call "$lea" $services/boutique-db)
    [[ $(body "$seen" .availability) != online ]] || break
    sleep 2
  done
}
online
same "Léa sees the database online" "online 1 applied" \
  "$(body "$seen" '"\(.availability) \(.readyCopies) \(.lastRequest.state)"')"
same "with its address" boutique-db "$(body "$seen" .endpoint.host | cut -d. -f1 | sed 's/-rw$//')"

platform=$(call "$marc" /platform)
same "the infra team sees what the database reserves" "200 true 250m 512Mi 1Gi" \
  "$(status "$platform") $(body "$platform" '.machines[0] | "\(.online) \(.used.cpu) \(.used.memory) \(.used.storage)"')"

database_token=$(token lea.martin psql)
kubectl -n boutique-ete run client --command \
  --image "$(kubectl -n boutique-ete get pod boutique-db-1 -o 'jsonpath={.spec.containers[?(@.name=="postgres")].image}')" -- sleep infinity
kubectl -n boutique-ete wait --for condition=Ready --timeout 60s pod/client
kubectl -n boutique-ete exec boutique-db-1 -c postgres -- \
  psql -d app -qc "set role app; create table orders (name text); insert into orders values ('granite')"
as_lea() { # as_lea <sql>: signs in to the database with the role `read`
  kubectl -n boutique-ete exec -i client -- env HOST=boutique-db-rw.boutique-ete.svc python3 - read "$database_token" "$1" \
    <"$work/connect.py" || true
}
access=$services/boutique-db/access/User/$(sub lea.martin)
refused='OAuth bearer authentication failed for user "read"'
same "Karim gives Léa an access" 204 "$(status "$(call "$karim" "$access" '{"role": "read"}' PUT)")"
for _ in {1..60}; do
  seen=$(call "$lea" $services/boutique-db)
  [[ $(body "$seen" .access.state) != confirmed ]] || break
  sleep 2
done
same "the platform confirms it" confirmed "$(body "$seen" .access.state)"
same "Léa reads a table with her FerrisKey account" granite "$(as_lea "select name from orders")"
same "she cannot write" "permission denied for table orders" "$(as_lea "delete from orders")"
same "Karim removes the access" 204 "$(status "$(call "$karim" "$access" '' DELETE)")"
for _ in {1..60}; do
  answer=$(as_lea "select name from orders")
  [[ $answer != "$refused" ]] || break
  sleep 2
done
same "Léa cannot connect any more" "$refused" "$answer"

resized=$(call "$lea" $services/boutique-db '{"resources": {"cpu": "200m", "memory": "512Mi", "storage": "1Gi"}}' PATCH)
same "Léa resizes the database" "200 200m" "$(status "$resized") $(body "$resized" .resources.cpu)"
same "Karim deletes the database" 204 "$(status "$(call "$karim" $services/boutique-db '' DELETE)")"
kubectl -n boutique-ete wait --for delete --timeout 180s postgres/boutique-db
same "it is gone" 404 "$(status "$(call "$lea" $services/boutique-db)")"
deleted=$(call "$lea" /projects/boutique-ete/deleted-services)
same "its data waits to be recovered" "200 boutique-db" \
  "$(status "$deleted") $(body "$deleted" '.items | map(.name) | join(",")')"
same "Léa recovers the database" 201 \
  "$(status "$(call "$lea" /projects/boutique-ete/deleted-services/boutique-db/recover '' POST)")"
online
same "the database is online again" online "$(body "$seen" .availability)"
for _ in {1..30}; do
  deleted=$(call "$lea" /projects/boutique-ete/deleted-services)
  [[ $(body "$deleted" '.items | length') != 0 ]] || break
  sleep 2
done
same "nothing is left to recover" "200 0" "$(status "$deleted") $(body "$deleted" '.items | length')"
