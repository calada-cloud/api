#!/usr/bin/env bash
# From a clone to a local Calada: PostgreSQL, FerrisKey, a k3d cluster with CloudNativePG and granit,
# the sample accounts and the sample teams. Run it again after a pull: every step can be repeated.
# Needs docker, k3d, kubectl, curl, jq, cargo and sqlx-cli.
set -euo pipefail
cd "$(dirname "$0")/.."
cnpg=1.31.0
granit=$(sed -n 's/^granit=//p' tests/e2e.sh)
cluster=${K3D_CLUSTER:-calada}
kube() { kubectl --context "k3d-$cluster" "$@"; }

[[ -f .env ]] || cp .env.example .env
docker compose up -d --wait

k3d cluster list "$cluster" >/dev/null 2>&1 || k3d cluster create "$cluster" --kubeconfig-switch-context=false
source=https://raw.githubusercontent.com/calada-cloud/granit/$granit
kube apply --server-side -f "https://github.com/cloudnative-pg/cloudnative-pg/releases/download/v$cnpg/cnpg-$cnpg.yaml"
kube apply -f "$source/contract/postgres.yaml" -f "$source/contract/deleted-service.yaml"
kube -n cnpg-system rollout status deploy/cnpg-controller-manager --timeout 180s
curl -fsSL "$source/deploy/granit.yaml" | sed "s|granit:dev|ghcr.io/calada-cloud/granit:$granit|" | kube apply -f -
kube -n granit rollout status deploy/granit --timeout 180s

sqlx migrate run
people=$(scripts/bootstrap-ferriskey.sh)
sub() { awk -v username="$1" '$1 == username { print $2 }' <<<"$people"; }
sed -e "s/0*-0000-0000-0000-000000000001/$(sub karim.haddad)/" \
  -e "s/0*-0000-0000-0000-000000000002/$(sub lea.martin)/" \
  -e "s/0*-0000-0000-0000-000000000003/$(sub paul.girard)/" \
  -e "s/0*-0000-0000-0000-000000000004/$(sub samira.benali)/" examples/teams.yaml >my-teams.yaml
if grep -q '^INFRA_TEAM=$' .env; then
  sed -i.bak "s/^INFRA_TEAM=$/INFRA_TEAM=$(sub marc.lefort)/" .env
  rm .env.bak
fi
cargo run -p calada-api -- import my-teams.yaml

cat <<'NEXT'

Ready. Start the API here:
  cargo run -p calada-api -- serve
and the console in its repository:
  VITE_API_URL=http://localhost:4200 VITE_AUTH_ISSUER=http://localhost:4210/realms/calada pnpm dev
Then open http://localhost:5173 and sign in as karim.haddad (owner), lea.martin (developer),
paul.girard (viewer), samira.benali (owner of another team) or marc.lefort (infra team).
They all have the password Calada-Sample-2026!
NEXT
