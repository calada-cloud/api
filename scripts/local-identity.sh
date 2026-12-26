#!/usr/bin/env bash
# Opens the databases of a local cluster with the accounts of a local FerrisKey: an https address in front
# of it, and the settings of granit. For development only. It can be run again.
# local-identity.sh <host:port of FerrisKey, from a pod> [kubectl options]
set -euo pipefail
cd "$(dirname "$0")/.."
upstream=$1
shift
options=("$@")
kube() { kubectl ${options[@]+"${options[@]}"} "$@"; }
version() { kube -n "$1" get configmap identity --ignore-not-found -o 'jsonpath={.metadata.resourceVersion}'; }
configure() { # configure <namespace> <deployment that reads it> <content...>: restarts it only for a change
  local before
  before=$(version "$1")
  kube -n "$1" create configmap identity "${@:3}" --dry-run=client -o yaml | kube apply -f -
  if [[ $(version "$1") != "$before" ]] && kube -n "$1" get deploy "$2" >/dev/null 2>&1; then
    kube -n "$1" rollout restart "deploy/$2"
  fi
}

host=identity.calada.svc
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

kube get namespace calada >/dev/null 2>&1 || kube create namespace calada
if ! kube -n calada get secret identity-tls >/dev/null 2>&1; then
  openssl req -x509 -newkey rsa:2048 -nodes -days 3650 -subj /CN=identity -addext basicConstraints=critical,CA:FALSE \
    -addext "subjectAltName=DNS:$host" -keyout "$work/tls.key" -out "$work/tls.crt" 2>/dev/null
  kube -n calada create secret tls identity-tls --cert "$work/tls.crt" --key "$work/tls.key"
fi
kube -n calada get secret identity-tls -o 'jsonpath={.data.tls\.crt}' | base64 -d >"$work/authority.pem"

cat >"$work/Caddyfile" <<'CADDY'
{
	admin off
	auto_https off
}
:8443 {
	tls /tls/tls.crt /tls/tls.key
	reverse_proxy {$UPSTREAM}
}
CADDY
configure calada identity --from-literal "UPSTREAM=$upstream" --from-file "$work/Caddyfile"
kube apply -f deploy/local/identity.yaml
kube -n calada rollout status deploy/identity --timeout 120s

configure granit granit --from-literal "IDENTITY_ISSUER=https://$host:8443/realms/${REALM:-calada}" \
  --from-file "IDENTITY_CA=$work/authority.pem"
kube -n granit rollout status deploy/granit --timeout 180s
