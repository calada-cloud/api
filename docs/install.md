# Installing Calada

From an empty Kubernetes cluster to a console that people sign in to, with databases that are backed up.

Every command runs from a clone of this repository, in one `bash` session: the later steps use the variables of the first one. Each step can be run again.

## What the cluster needs

| Need | Detail |
|---|---|
| Kubernetes 1.35 or later, with containerd 2.1 or later | Databases load the sign-in module from an image volume. `kubectl get nodes -o wide` shows both versions. |
| A default `StorageClass` | For the volumes of the databases. Use one that can grow volumes: increasing the storage of a database needs it. |
| An ingress controller | It has to end TLS itself and send `X-Forwarded-Proto`. FerrisKey builds its address from it. |
| [cert-manager](https://cert-manager.io) 1.22, with a `ClusterIssuer` | Its authority can be public, such as Let's Encrypt, or private. The workstations of the people who use Calada have to trust a private one. |
| Three DNS names that lead to the ingress | `console.`, `api.` and `id.`, under your domain. The pods must be able to reach `id.` too. |
| An S3 bucket | Its storage must support STS `AssumeRole` with a session policy. AWS S3 and RustFS do. In `https`, its certificate has to come from a public authority. |
| [metrics-server](https://github.com/kubernetes-sigs/metrics-server) | Optional. Without it, the console does not show the CPU and memory that databases use. |

On your workstation: `bash`, `kubectl`, `helm`, `curl`, `jq` and `openssl`.

## Versions

These versions were tested together. No repository of Calada has a release yet, so its images are named by commit. Do not install CloudNativePG 1.32 or later: it removes the kind of backup that granit and this guide use.

| Component | Version |
|---|---|
| CloudNativePG | 1.31.0 |
| FerrisKey | 0.12.1 |
| granit | `b0bd179105fe2105d4c33b2c20f86bba97b69c2b` |
| API | `5ecec5b1fabc5f31ea178c7eb53193ff015a1a87` |
| Console | `5b5b06076cd695b0d4d0fa62c0bf26372d0d7c92` |

## 1. Settings

Replace the values of the first block with yours.

```sh
domain=example.org
ingress_class=nginx
cluster_issuer=letsencrypt
s3_endpoint=https://s3.example.org
s3_region=us-east-1
s3_bucket=calada-backups
admin_email=platform@example.org
authority=
```

When the certificates come from a private authority, set `authority` to the path of its certificate, in PEM. Your workstation has to trust it too, or `curl` fails in step 4.

On AWS, granit also needs a role: see [its backup settings](https://github.com/calada-cloud/granit#backups).

```sh
read -rp 'Access key of the bucket: ' s3_key
read -rsp 'Secret key of the bucket: ' s3_secret
```

```sh
set -u
cnpg=1.31.0
ferriskey=0.12.1
granit=b0bd179105fe2105d4c33b2c20f86bba97b69c2b
api=5ecec5b1fabc5f31ea178c7eb53193ff015a1a87
console=5b5b06076cd695b0d4d0fa62c0bf26372d0d7c92
issuer=https://id.$domain/api/realms/calada
apply() { kubectl create "$@" --dry-run=client -o yaml | kubectl apply -f -; }
```

Check that `kubectl config current-context` names the right cluster.

## 2. CloudNativePG

```sh
kubectl apply --server-side -f "https://github.com/cloudnative-pg/cloudnative-pg/releases/download/v$cnpg/cnpg-$cnpg.yaml"
kubectl -n cnpg-system rollout status deploy/cnpg-controller-manager --timeout 180s
```

## 3. The databases of the platform

FerrisKey and the API each have a PostgreSQL database, backed up every night to the bucket. CloudNativePG creates their passwords.

```sh
platform_database() { # platform_database <namespace>
  apply namespace "$1"
  apply -n "$1" secret generic platform-backup --from-literal "id=$s3_key" --from-literal "key=$s3_secret" \
    --from-literal "region=$s3_region"
  kubectl apply -n "$1" -f - <<YAML
apiVersion: postgresql.cnpg.io/v1
kind: Cluster
metadata:
  name: $1-db
spec:
  instances: 2
  imageName: ghcr.io/cloudnative-pg/postgresql:18
  storage: { size: 5Gi }
  bootstrap:
    initdb: { database: $1, owner: $1 }
  backup:
    retentionPolicy: 30d
    barmanObjectStore:
      destinationPath: s3://$s3_bucket/$1/
      endpointURL: $s3_endpoint
      s3Credentials:
        accessKeyId: { name: platform-backup, key: id }
        secretAccessKey: { name: platform-backup, key: key }
        region: { name: platform-backup, key: region }
      wal: { compression: gzip }
      data: { compression: gzip }
---
apiVersion: postgresql.cnpg.io/v1
kind: ScheduledBackup
metadata:
  name: $1-db
spec:
  cluster: { name: $1-db }
  method: barmanObjectStore
  schedule: "0 0 2 * * *"
  immediate: true
YAML
}
platform_database ferriskey
platform_database calada
kubectl -n ferriskey wait --for condition=Ready --timeout 600s cluster.postgresql.cnpg.io/ferriskey-db
kubectl -n calada wait --for condition=Ready --timeout 600s cluster.postgresql.cnpg.io/calada-db
```

## 4. FerrisKey

`SECRETS_ENCRYPTION_KEYS` seals the signing keys and the other secrets that FerrisKey keeps in its database. The command creates it only once.

```sh
kubectl -n ferriskey get secret ferriskey-keys >/dev/null 2>&1 || kubectl -n ferriskey create secret generic ferriskey-keys \
  --from-literal "SECRETS_ENCRYPTION_KEYS=k1:$(openssl rand -base64 32)"
```

> **Keep a copy of this key outside of the cluster.** Without it, a backup of FerrisKey cannot be used. To read it: `kubectl -n ferriskey get secret ferriskey-keys -o 'jsonpath={.data.SECRETS_ENCRYPTION_KEYS}' | base64 -d`

```sh
helm upgrade --install ferriskey oci://ghcr.io/ferriskey/charts/ferriskey --version "$ferriskey" -n ferriskey -f - <<YAML
publicHost: id.$domain
postgresql: { enabled: false }
database:
  host: ferriskey-db-rw
  passwordSecret: { create: false, name: ferriskey-db-app, key: password }
api:
  admin: { email: $admin_email }
  server:
    allowedOrigins: ["https://id.$domain", "https://console.$domain"]
  envFrom:
    - secretRef: { name: ferriskey-keys }
ingress:
  enabled: true
  class: $ingress_class
  annotations: { cert-manager.io/cluster-issuer: $cluster_issuer }
  tls:
    - { hosts: [id.$domain], secretName: ferriskey-tls }
YAML
kubectl -n ferriskey rollout status deploy/ferriskey-api --timeout 300s
kubectl -n ferriskey wait --for condition=Ready --timeout 300s certificate/ferriskey-tls
curl -fsS --retry 20 --retry-delay 3 --retry-all-errors "https://id.$domain/api/health/ready"
```

Create the realm, with the clients of the console and of `psql`:

```sh
FERRISKEY_ADMIN_PASSWORD=$(kubectl -n ferriskey get secret ferriskey-api-admin -o 'jsonpath={.data.password}' | base64 -d) \
  FERRISKEY_URL=https://id.$domain/api CONSOLE_ORIGIN=https://console.$domain scripts/prepare-realm.sh
```

The two lines this prints must be the same. If they are not, the ingress does not send `X-Forwarded-Proto: https`.

```sh
echo "$issuer"
curl -fsS "$issuer/.well-known/openid-configuration" | jq -r .issuer
```

## 5. The first accounts

People sign in to Calada with an account of the `calada` realm. Create one for each member of the infra team, and one for each person of the first teams.

1. Open `https://id.<your domain>`, and sign in as `admin`. This prints the password:

   ```sh
   kubectl -n ferriskey get secret ferriskey-api-admin -o 'jsonpath={.data.password}' | base64 -d; echo
   ```

2. Open the realm `calada`, then **Users** and **New user**. Give the first and last names: Calada shows them.
3. Open the account. In **Credentials**, set a password and leave it **Temporary**: the person changes it when they first sign in.
4. Note the **Identifier** of the account. This is its `sub`, which Calada knows the person by.

## 6. granit

```sh
source=https://raw.githubusercontent.com/calada-cloud/granit/$granit
kubectl apply -f "$source/contract/postgres.yaml" -f "$source/contract/deleted-service.yaml"
apply namespace granit
apply -n granit configmap identity --from-literal "IDENTITY_ISSUER=$issuer" \
  ${authority:+--from-file "IDENTITY_CA=$authority"}
apply -n granit configmap backup-storage --from-literal "BACKUP_ENDPOINT=$s3_endpoint" \
  --from-literal "BACKUP_BUCKET=$s3_bucket" --from-literal "BACKUP_REGION=$s3_region"
apply -n granit secret generic backup-storage --from-literal "BACKUP_ACCESS_KEY_ID=$s3_key" \
  --from-literal "BACKUP_SECRET_ACCESS_KEY=$s3_secret"
curl -fsSL "$source/deploy/granit.yaml" | sed "s|granit:dev|ghcr.io/calada-cloud/granit:$granit|" | kubectl apply -f -
kubectl -n granit rollout restart deploy/granit
kubectl -n granit rollout status deploy/granit --timeout 180s
```

## 7. The API

Give the identifiers of the infra team, separated by commas:

```sh
read -rp 'Identifiers of the infra team: ' infra_team
```

```sh
database=$(kubectl -n calada get secret calada-db-app -o 'jsonpath={.data.uri}' | base64 -d)
apply -n calada secret generic calada-api --from-literal "DATABASE_URL=$database"
apply -n calada configmap calada-api --from-literal "AUTH_ISSUER=$issuer" --from-literal AUTH_PSQL_CLIENT_ID=psql \
  --from-literal "INFRA_TEAM=$infra_team" --from-literal "ALLOWED_ORIGINS=https://console.$domain" \
  ${authority:+--from-file "AUTH_CA=$authority"}
curl -fsSL "https://raw.githubusercontent.com/calada-cloud/api/$api/deploy/calada-api.yaml" \
  | sed "s|calada-api:dev|ghcr.io/calada-cloud/api:$api|" | kubectl apply -f -
kubectl -n calada rollout restart deploy/calada-api
kubectl -n calada rollout status deploy/calada-api --timeout 180s
expose() { # expose <service> <host>
  kubectl -n calada create ingress "$1" --class "$ingress_class" --annotation "cert-manager.io/cluster-issuer=$cluster_issuer" \
    --rule "$2/*=$1:http,tls=$1-tls" --dry-run=client -o yaml | kubectl apply -f -
  kubectl -n calada wait --for create --timeout 60s "certificate/$1-tls"
  kubectl -n calada wait --for condition=Ready --timeout 300s "certificate/$1-tls"
}
expose calada-api "api.$domain"
curl -fsS --retry 20 --retry-delay 3 --retry-all-errors "https://api.$domain/health/ready"
```

## 8. The first organization

Write `my-teams.yaml` with your organization, the people of its first teams and its quota. The `id` of a member is the identifier of their account:

```yaml
organizations:
  - id: example
    name: Example
    members:
      - { id: <identifier>, name: Karim Haddad, role: owner }
      - { id: <identifier>, name: Léa Martin, role: member }
    quota: { cpu: "32", memory: 128Gi, storage: 2Ti }
    teams: []
```

Keep `teams` empty: an import creates a team without a project, and the console creates the first project of a team only with the team. The quotas of all the organizations together should fit in the cluster.

Then import the file:

```sh
apply -n calada configmap teams --from-file teams.yaml=my-teams.yaml
kubectl -n calada delete job import --ignore-not-found
kubectl apply -f - <<YAML
apiVersion: batch/v1
kind: Job
metadata:
  name: import
  namespace: calada
spec:
  backoffLimit: 0
  template:
    spec:
      restartPolicy: Never
      containers:
        - name: import
          image: ghcr.io/calada-cloud/api:$api
          args: [import, /etc/calada/teams.yaml]
          envFrom:
            - secretRef: { name: calada-api }
          volumeMounts:
            - { name: teams, mountPath: /etc/calada }
      volumes:
        - name: teams
          configMap: { name: teams }
YAML
kubectl -n calada wait --for condition=Complete --timeout 60s job/import
```

If the last command times out, `kubectl -n calada logs job/import` says what is wrong in the file. Nothing was imported.

From now on, use the console. Another import would put back the quota of the file: see [Organizations, projects and teams](../README.md#organizations-projects-and-teams).

## 9. The console

```sh
apply -n calada configmap calada-console --from-literal "VITE_API_URL=https://api.$domain" \
  --from-literal "VITE_AUTH_ISSUER=$issuer"
curl -fsSL "https://raw.githubusercontent.com/calada-cloud/console/$console/deploy/calada-console.yaml" \
  | sed "s|calada-console:dev|ghcr.io/calada-cloud/console:$console|" | kubectl apply -f -
kubectl -n calada rollout restart deploy/calada-console
kubectl -n calada rollout status deploy/calada-console --timeout 180s
expose calada-console "console.$domain"
```

## 10. Check the installation

1. Open `https://console.<your domain>` and sign in with the account of an owner of the organization.
2. Create a team, with its owner and its first project. It starts with a small quota, enough for one database of the size **Petite**. You can raise it on its page.
3. As the owner of the team, create a PostgreSQL 18 database in the project, in the size **Petite**.
4. Wait until the console shows it online. The first backup starts at once.
5. Check that the backup succeeded:

   ```sh
   kubectl get postgres -A
   ```

   `LAST BACKUP` has a date. If it stays empty, `kubectl -n <project> describe postgres <name>` says why in the condition `BackedUp`.

6. In the console, give yourself an access to the database, and wait until it is confirmed.

The two databases of the platform have their own backups: `kubectl get backups.postgresql.cnpg.io -A` shows them as `completed`.

## Opening databases from a workstation

By default, databases are only reached from inside the cluster. To give them an address and a certificate, with the `psql` command shown in the console, follow [the guide of granit](https://github.com/calada-cloud/granit#access-from-outside-the-cluster). It also needs services of type `LoadBalancer` and a wildcard DNS or ExternalDNS.

## What this guide does not cover

- Restoring the databases of FerrisKey and of the API from the bucket. [CloudNativePG](https://cloudnative-pg.io/docs/1.31/recovery/) says how.
- Upgrading from one set of versions to another.
