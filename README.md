# api

The API of [Calada](https://github.com/calada-cloud), the open source internal cloud: teams, projects, quotas and audit log.

It follows [`openapi/calada.yaml`](https://github.com/calada-cloud/contracts/blob/main/openapi/calada.yaml) from the `contracts` repository.

> **Status: foundations only.** The API starts, checks its database and answers `/health`. No operation of the contract is available yet.

## Run

You need Docker, Rust and [sqlx-cli](https://crates.io/crates/sqlx-cli).

```sh
cp .env.example .env
docker compose up -d --wait
sqlx migrate run
cargo run -p calada-api
```

The API listens on http://localhost:4200, and its documentation is on http://localhost:4200/docs.

## Layout

| Path | Content |
|---|---|
| `apps/api` | The binary: configuration, router, OpenAPI document |
| `libs/core` | `application` (use cases) and `infrastructure` (adapters). `domain` comes with the first operation |
| `libs/handlers` | What the HTTP handlers share: state, errors, health |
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
