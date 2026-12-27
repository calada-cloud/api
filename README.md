# api

The API of [Calada](https://github.com/calada-cloud), the open source internal cloud: teams, projects, quotas and audit log.

It follows [`openapi/calada.yaml`](https://github.com/calada-cloud/contracts/blob/main/openapi/calada.yaml) from the `contracts` repository.

> **Status: alpha.** The organizations of a person are listed. An organization, its members and its teams can be read. The role of a member can be changed, and members removed. Organizations can be created, renamed and deleted, teams created and deleted, and their members added and removed. The quotas of the organizations can be read and changed. Projects can be created, read and deleted, and people and teams given a role on them. Databases can be created, changed and deleted, deleted ones listed and recovered, accesses given, quotas and rules changed, and the audit log read. A new database can be a copy of the backup of another one. [The open issues](https://github.com/calada-cloud/api/issues) say which operations of the contract are missing.

## Run

You need Docker, k3d, kubectl, Rust, jq and [sqlx-cli](https://crates.io/crates/sqlx-cli).

```sh
scripts/local.sh
cargo run -p calada-api -- serve
```

`scripts/local.sh` goes from a clone to a local Calada, and can be run again after a pull:

- it copies `.env.example` to `.env` when there is none, and starts PostgreSQL and FerrisKey with Docker Compose;
- it creates the k3d cluster `calada`, without touching the current context, and installs CloudNativePG and the image of [granit](https://github.com/calada-cloud/granit) that `tests/e2e.sh` is tested with;
- it migrates the database, creates the `calada` realm in the local FerrisKey with sample accounts, and puts the `sub` of Marc Lefort in `INFRA_TEAM` when it is empty;
- it puts the local FerrisKey behind an `https` address inside the cluster, with a certificate that it creates there, and gives this address to granit: an access given in the console then becomes `confirmed`;
- it writes `my-teams.yaml`, a copy of [`examples/teams.yaml`](examples/teams.yaml) with the `sub` of the sample accounts, and imports it.

Then start the [console](https://github.com/calada-cloud/console) in its repository:

```sh
VITE_API_URL=http://localhost:4200 VITE_AUTH_ISSUER=http://localhost:4210/realms/calada pnpm dev
```

The sample accounts are `karim.haddad` (owner of the organization), `lea.martin` and `paul.girard` (in the team Produit web with Karim), `samira.benali` (in the team Données) and `marc.lefort` (infra team), with the password `Calada-Sample-2026!`.

The databases of the local cluster have no address outside of it, so the console shows no `psql` command. The cluster runs Kubernetes 1.36, because access by identity needs 1.35: the script stops on an older one, and says how to remove it.

To remove the cluster and the data: `docker compose down --volumes`, then `k3d cluster delete calada`. In the other order, k3d leaves its Docker network behind, because FerrisKey is connected to it.

The API listens on http://localhost:4200, and its documentation is on http://localhost:4200/docs. `scripts/bootstrap-ferriskey.sh` prints the `sub` of each sample account: put another one in `INFRA_TEAM` of `.env` to give it the rights of the infra team.

To call the API as Léa:

```sh
token=$(curl -s http://localhost:4210/realms/calada/protocol/openid-connect/token \
  -d grant_type=password -d client_id=calada-console \
  -d username=lea.martin --data-urlencode 'password=Calada-Sample-2026!' | jq -r .access_token)
curl -H "Authorization: Bearer $token" http://localhost:4200/api/v1/session
```

## Sign-in

The API accepts an access token signed by the FerrisKey realm in `AUTH_ISSUER`, meant for `AUTH_AUDIENCE`. FerrisKey does not put `calada-api` in the audience by itself: the client needs a scope with an `oidc-audience-mapper`, as in `scripts/prepare-realm.sh`. `AUTH_ISSUER` must be the exact `iss` of the tokens, and the API must reach FerrisKey at that address. When its certificate comes from a private authority, put this authority in `AUTH_CA`, in PEM. It can hold several certificates, and the public authorities stay trusted.

`AUTH_PSQL_CLIENT_ID` names the public FerrisKey client that people open databases with. The details of a database then have a `connection`, with what `psql` 18 needs. It is `null` when the database runs PostgreSQL 17 or has no address outside the platform, and for every database without this setting or when `AUTH_ISSUER` is not in `https`, which `psql` refuses. The client needs the device flow and the `granit` scope, as in `scripts/prepare-realm.sh`. Do not give this scope to the console: a client that has it can open the databases of whoever signs in to it.

## Organizations, projects and teams

A project belongs to an organization. Every member of the organization can create one, and becomes its owner. The owners of a project give a role on it, `owner`, `developer` or `viewer`, to the people and to the teams of the organization. The highest role of a person counts. The owners of the organization are owners of all its projects. Somebody without a role does not see the project.

A team is a group of people. It has no role by itself: only the owners of the organization, and the infra team, create it, delete it and change its members.

The first organizations, teams, members and quotas come from a YAML file. `calada-api import` adds and updates, all or nothing. It never removes anything: someone who is no longer in the file keeps their role. It also puts back the quotas and the maximums of the file, over what was changed through the API.

An organization has a quota, that its projects share. The file can give it: a quota under the sum of the quotas of its projects refuses the whole file. Without it, the current quota stays, raised to the sum of the quotas of the projects when it is lower. An organization that never had one is at zero, and nobody can create a project in it.

The file can also give a quota, a maximum and roles to the projects of the organization. An import does not create a project: a project, a team or a person that the organization does not have refuses the whole file.

An organization can list its members, each `owner` or `member`. The members of its teams are members of the organization: an import gives them the role `member` and never lowers a role that they have.

Through the API, the owners of an organization change the role of its members and remove them, except themselves. Someone removed from an organization leaves its teams, and loses their roles on its projects and the accesses they were given by name on its services. A project can stay without an owner of its own: the owners of the organization still manage it.

The infra team creates and deletes organizations through the API. A new one has no team, no member and a quota of zero. Its owners, and the infra team, rename it.

Only a project without a service, deleted or not, is deleted, and only an organization without a project. Deleting a team takes away the roles that it gave, and leaves the projects.

A project starts with a quota of 2 CPU, 4Gi of memory and 20Gi of storage, that `--new-project-cpu`, `--new-project-memory` and `--new-project-storage` of `calada-api serve` change (`NEW_PROJECT_CPU`, `NEW_PROJECT_MEMORY`, `NEW_PROJECT_STORAGE`). It is refused when its organization has not enough left. A service only uses the quota of its own project.

An identifier is never given twice: `directory.used_identifiers` keeps those of what was deleted or renamed, and a new "Boutique" then becomes `boutique-2`. An import is not held to this: a file that names something deleted creates it again with the same identifier, and its old audit entries show again to the owners of its organization.

The infra team changes the quota of an organization through the API. The quotas of all the organizations together cannot grow above what the online nodes offer (`status.allocatable`). The owners of an organization, and the infra team, change the quotas and the rules of its projects: the quotas of the projects together cannot grow above the quota of the organization. For the storage, this is the disk of the nodes: Kubernetes does not know the size of a storage outside of them.

## Platform

The infra team sees each node with what it offers, and what the pods of the projects request on it. The storage is the size that the volumes of these pods ask for.

At 00:00 UTC, `calada-api serve` records the memory that all the databases reserve, and keeps 30 days. If it is stopped at midnight, or Kubernetes does not answer in the next five minutes, the day is missing.

`contract/calada.yaml` is a copy of the contract, without the changes that the API does not follow yet. The tests compare every answer of the API with it.

## Projects

A project is a namespace with the label `calada.cloud/project`, whose value is the `uid` of the project in the database. A namespace that exists without this value is never used: its name is taken.

A creation is first written to `provisioning.pending_creations`, then sent to Kubernetes, then settled with its audit entry. If the answer of Kubernetes is lost or the API crashes, the creation is settled two minutes later. Until then its name is taken.

Deleting a project removes it from the database, not its namespace: the service account of the API cannot delete one. A namespace left behind has a label `calada.cloud/project` whose value is no longer the `uid` of a project. To find them, compare the two lists, then delete each one that is left with `kubectl delete namespace`:

```sh
kubectl get namespaces -l calada.cloud/project -L calada.cloud/project
psql "$DATABASE_URL" -c 'SELECT id, uid FROM directory.projects'
```

A project being created has its namespace before it is in `directory.projects`: check `provisioning.pending_creations` too.

Outside of a cluster, `KUBE_CONTEXT` is required: the API never uses the current context of kubectl.

## Services

A database is a `Postgres` resource in the namespace of its project. [granit](https://github.com/calada-cloud/granit) makes it run; without granit, a database stays `starting` or `unknown`. A `Postgres` applied with `kubectl` is listed and counted like the others, with `createdBy: null`.

The API sums what the databases of a project ask for, copies included, and adds the creations in flight. It holds a lock on the quota of the project while it does so: two creations cannot take the same room. When Kubernetes does not answer, nothing is created. The quota does not stop someone who uses `kubectl`.

A change checks only what it adds: lowering a database is never refused, even in a project that is over its quota. Deleting a database deletes the `Postgres` resource. granit keeps its data during `retainDays`, as a `DeletedService` resource. Until the data is erased, the deleted database counts against the quota, keeps its name, and can be recovered.

An access is one line of `spec.access` on the `Postgres` resource. It works once `access.state` is `confirmed`. For that, granit needs its [`identity` settings](https://github.com/calada-cloud/granit#access-by-identity), and the database has to run PostgreSQL 18: PostgreSQL 17 has no access by identity.

## Audit log

Every change leaves one entry in `audit.entries`, whether it was made, refused or failed. Each entry names its organization. The infra team reads the whole log, and the owners of an organization read the log of their organization. The members of a project read the changes that were made in it. An entry never changes: triggers refuse it. It is erased after one year.

## In a cluster

[`docs/install.md`](docs/install.md) installs all of Calada, from an empty cluster to a console that people sign in to. This section is about the API alone.

The image is `ghcr.io/calada-cloud/api`, for `linux/amd64` and `linux/arm64`. Every commit of `main` has a tag with its full SHA, every release `v1.2.3` has the tag `1.2.3`. A tag never moves.

[granit](https://github.com/calada-cloud/granit#installing-a-published-version) has to be installed first. [`deploy/calada-api.yaml`](deploy/calada-api.yaml) runs the API in the namespace `calada`, and needs two objects there that it does not contain:

- a Secret `calada-api` with `DATABASE_URL`;
- a ConfigMap `calada-api` with `AUTH_ISSUER`, `INFRA_TEAM` and `ALLOWED_ORIGINS`, `AUTH_PSQL_CLIENT_ID` to let people open databases from their workstation, and `AUTH_CA` when the certificate of FerrisKey comes from a private authority.

Then, with `ref` set to a commit SHA of `main`:

```sh
ref=<commit SHA>
curl -sSfL "https://raw.githubusercontent.com/calada-cloud/api/$ref/deploy/calada-api.yaml" \
  | sed "s|calada-api:dev|ghcr.io/calada-cloud/api:$ref|" | kubectl apply -f -
```

For a release, use `v1.2.3` in the URL and `1.2.3` as the image tag.

`calada-api migrate` runs before each start. The service account can read and create namespaces, read, create, change and delete `postgreses`, and read and change `deletedservices`. It can list the nodes, the pods and the volume claims, for the quotas and `GET /platform`. This is in the whole cluster: Kubernetes cannot limit it to the namespaces of Calada. It cannot change or delete a namespace, and cannot read secrets.

## Layout

| Path | Content |
|---|---|
| `apps/api` | The binary (`serve` and `import`), router, OpenAPI document |
| `libs/core` | `domain`, `application` (use cases) and `infrastructure` (adapters) |
| `libs/auth` | Verification of FerrisKey tokens |
| `libs/handlers` | What the HTTP handlers share: state, errors, authentication, health |
| `libs/handlers-audit`, `-identity`, `-catalog`, `-organizations`, `-platform`, `-projects`, `-quotas`, `-services`, `-teams` | One file per operation of the contract |
| `libs/macros` | `#[transactional]` and `#[repository]` |
| `libs/common` | Errors shared by every crate |
| `libs/args` | Command line and environment |
| `deploy` | Manifest of the API |
| `docs/install.md` | Installing Calada in a cluster |
| `tests/e2e.sh` | From an empty k3d cluster to a database that is online |
| `migrations` | One PostgreSQL schema per concern: `directory`, `quotas`, `provisioning`, `audit`, `platform` |

Services are not stored in the database: Kubernetes is the source of truth.

## Check

After changing a query, run `cargo sqlx prepare --workspace`.

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
REQUIRE_DATABASE_URL=1 DATABASE_URL=postgres://calada:calada@localhost:5452/calada cargo test --workspace
```

The end-to-end test installs CloudNativePG, granit, FerrisKey and the API in a k3d cluster of its own, then creates a database through the API, waits until it is online, deletes it and recovers it. The first run builds two images.

```sh
k3d cluster create calada-e2e --kubeconfig-switch-context=false
tests/e2e.sh
k3d cluster delete calada-e2e
```

## License

[Apache 2.0](LICENSE)
