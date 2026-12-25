# api

The API of [Calada](https://github.com/calada-cloud), the open source internal cloud: teams, projects, quotas and audit log.

It follows [`openapi/calada.yaml`](https://github.com/calada-cloud/contracts/blob/main/openapi/calada.yaml) from the `contracts` repository.

> **Status: sign-in only.** Of the contract, the API answers `GET /session`. Projects and services come next.

## Run

You need Docker, Rust, jq and [sqlx-cli](https://crates.io/crates/sqlx-cli).

```sh
cp .env.example .env
docker compose up -d --wait
sqlx migrate run
scripts/bootstrap-ferriskey.sh
cargo run -p calada-api
```

The API listens on http://localhost:4200, and its documentation is on http://localhost:4200/docs. The script creates the `calada` realm in the local FerrisKey with sample accounts, and prints the `sub` of each one. Put one of them in `INFRA_TEAM` to give it the rights of the infra team.

To call the API as Léa:

```sh
token=$(curl -s http://localhost:4210/realms/calada/protocol/openid-connect/token \
  -d grant_type=password -d client_id=calada-console \
  -d username=lea.martin --data-urlencode 'password=Calada-Sample-2026!' | jq -r .access_token)
curl -H "Authorization: Bearer $token" http://localhost:4200/api/v1/session
```

## Sign-in

The API accepts an access token signed by the FerrisKey realm in `AUTH_ISSUER`, meant for `AUTH_AUDIENCE`. FerrisKey does not put `calada-api` in the audience by itself: the client needs a scope with an `oidc-audience-mapper`, as in `scripts/bootstrap-ferriskey.sh`. `AUTH_ISSUER` must be the exact `iss` of the tokens, and the API must reach FerrisKey at that address.

## Layout

| Path | Content |
|---|---|
| `apps/api` | The binary: configuration, router, OpenAPI document |
| `libs/core` | `domain`, `application` (use cases) and `infrastructure` (adapters) |
| `libs/auth` | Verification of FerrisKey tokens |
| `libs/handlers` | What the HTTP handlers share: state, errors, authentication, health |
| `libs/handlers-identity` | `GET /session` |
| `libs/common` | Errors shared by every crate |
| `libs/args` | Command line and environment |
| `migrations` | One PostgreSQL schema per concern: `directory`, `quotas`, `provisioning`, `audit` |

Services are not stored in the database: Kubernetes is the source of truth.

## Check

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
REQUIRE_DATABASE_URL=1 DATABASE_URL=postgres://calada:calada@localhost:5452/calada cargo test --workspace
```

## License

[Apache 2.0](LICENSE)
