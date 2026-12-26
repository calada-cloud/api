use std::collections::HashSet;

use calada_common::CoreError;
use k8s_openapi::apimachinery::pkg::apis::meta::v1::Time;
use kube::{CustomResource, ResourceExt};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::postgres::{Postgres, PostgresSpec};
use crate::domain::{
    identifier::Identifier,
    service::{Database, DeletedDatabase, Inventory},
};

const POSTGRES: &str = "Postgres";
const RECOVERED_FROM: &str = "calada.cloud/recovered-from";

#[derive(CustomResource, Clone, Debug, Deserialize, Serialize)]
#[kube(
    group = "calada.cloud",
    version = "v1alpha1",
    kind = "DeletedService",
    plural = "deletedservices",
    namespaced,
    status = "DeletedServiceStatus",
    schema = "disabled"
)]
#[serde(rename_all = "camelCase")]
pub struct DeletedServiceSpec {
    #[serde(default)]
    recover: bool,
    deleted_at: Time,
    source: Source,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct Source {
    kind: String,
    name: String,
    spec: Value,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DeletedServiceStatus {
    erase_at: Option<Time>,
}

impl DeletedService {
    fn database(&self, project: Identifier) -> Result<Database, serde_json::Error> {
        let source = &self.spec.source;
        let spec = PostgresSpec::deserialize(&source.spec)?;
        Ok(Postgres::new(&source.name, spec).into_database(project))
    }

    pub fn into_recovered(self, project: Identifier) -> Result<Database, CoreError> {
        let mut database = self.database(project).map_err(|error| {
            let name = self.name_any();
            CoreError::Internal(format!("the spec kept by {name} cannot be read: {error}"))
        })?;
        database.created_at = jiff::Timestamp::now();
        Ok(database)
    }

    fn into_deleted(self, project: Identifier) -> Option<DeletedDatabase> {
        let database = match self.database(project) {
            Ok(database) => database,
            Err(error) => {
                let name = self.name_any();
                tracing::warn!(%name, %error, "the spec of a deleted service cannot be read");
                return None;
            }
        };
        let erase_at = self.status.and_then(|status| status.erase_at);
        Some(deleted(
            database,
            self.spec.deleted_at.0,
            erase_at.map(|at| at.0),
        ))
    }
}

pub fn resource_name(postgres: &str) -> String {
    format!("postgres-{postgres}")
}

pub fn is_deleting(postgres: &Postgres) -> bool {
    postgres.metadata.deletion_timestamp.is_some()
}

pub fn existing(postgreses: Vec<(Identifier, Postgres)>) -> Vec<Database> {
    let mut databases = postgreses
        .into_iter()
        .filter(|(_, postgres)| !is_deleting(postgres))
        .map(|(project, postgres)| postgres.into_database(project))
        .collect::<Vec<_>>();
    databases.sort_by(|a, b| (&a.project, &a.name).cmp(&(&b.project, &b.name)));
    databases
}

pub fn inventory(
    postgreses: Vec<(Identifier, Postgres)>,
    deleted_services: Vec<(Identifier, DeletedService)>,
) -> Inventory {
    let recovered = postgreses
        .iter()
        .filter(|(_, postgres)| !is_deleting(postgres))
        .filter_map(|(project, postgres)| {
            let uid = postgres.annotations().get(RECOVERED_FROM)?;
            Some((project.clone(), postgres.name_any(), uid.clone()))
        })
        .collect::<HashSet<_>>();
    let held = deleted_services
        .iter()
        .map(|(project, service)| (project.clone(), service.name_any()))
        .collect::<HashSet<_>>();
    let unrecorded = postgreses
        .iter()
        .filter_map(|(project, postgres)| {
            let at = postgres.metadata.deletion_timestamp.as_ref()?.0;
            let key = (project.clone(), resource_name(&postgres.name_any()));
            let database = || postgres.clone().into_database(project.clone());
            (!held.contains(&key)).then(|| deleted(database(), at, None))
        })
        .collect::<Vec<_>>();
    let recorded = deleted_services
        .into_iter()
        .filter(|(project, service)| {
            let name = service.spec.source.name.clone();
            let uid = service.uid().unwrap_or_default();
            service.spec.source.kind == POSTGRES
                && !recovered.contains(&(project.clone(), name, uid))
        })
        .filter_map(|(project, service)| service.into_deleted(project));
    let mut deleted = recorded.chain(unrecorded).collect::<Vec<_>>();
    deleted.sort_by(|a, b| {
        let by_name = || (&a.project, &a.name).cmp(&(&b.project, &b.name));
        b.deleted_at.cmp(&a.deleted_at).then_with(by_name)
    });
    Inventory {
        databases: existing(postgreses),
        deleted,
    }
}

fn deleted(
    database: Database,
    deleted_at: jiff::Timestamp,
    recoverable_until: Option<jiff::Timestamp>,
) -> DeletedDatabase {
    DeletedDatabase {
        project: database.project,
        name: database.name,
        version: database.version,
        copies: database.copies,
        resources: database.resources,
        deleted_at,
        recoverable_until,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const AT: &str = "2026-12-22T14:05:31Z";

    fn project() -> Identifier {
        Identifier::try_from("boutique".to_owned()).unwrap()
    }

    fn service(spec: Value, status: Value) -> DeletedService {
        let mut resource = json!({
            "apiVersion": "calada.cloud/v1alpha1",
            "kind": "DeletedService",
            "metadata": {"name": "postgres-stats-db", "namespace": "boutique", "uid": "u-1"},
            "spec": {
                "deletedAt": AT,
                "source": {"kind": "Postgres", "name": "stats-db", "spec": spec},
            },
        });
        if !status.is_null() {
            resource["status"] = status;
        }
        serde_json::from_value(resource).unwrap()
    }

    fn spec(cpu: &str) -> Value {
        json!({"version": "17", "resources": {"cpu": cpu, "memory": "2Gi", "storage": "20Gi"}})
    }

    fn postgres(metadata: Value) -> (Identifier, Postgres) {
        let resource = json!({
            "apiVersion": "calada.cloud/v1alpha1",
            "kind": "Postgres",
            "metadata": metadata,
            "spec": spec("1"),
        });
        (project(), serde_json::from_value(resource).unwrap())
    }

    fn found(postgreses: Vec<(Identifier, Postgres)>, services: Vec<DeletedService>) -> Inventory {
        let services = services.into_iter().map(|it| (project(), it));
        inventory(postgreses, services.collect())
    }

    #[test]
    fn a_deleted_service_says_what_it_keeps() {
        let erase_at = "2026-12-29T14:05:31Z";
        let status = json!({"eraseAt": erase_at});
        let deleted = service(spec("1"), status).into_deleted(project()).unwrap();
        assert_eq!(deleted.name, "stats-db");
        assert_eq!(deleted.version, "17");
        assert_eq!(deleted.copies, 1);
        assert_eq!(deleted.resources.cpu_millicores, 1000);
        assert_eq!(deleted.resources.memory_mib, 2048);
        assert_eq!(deleted.deleted_at, AT.parse().unwrap());
        assert_eq!(deleted.recoverable_until, Some(erase_at.parse().unwrap()));
    }

    #[test]
    fn an_amount_too_large_fills_the_quota_and_an_unreadable_spec_is_skipped() {
        let huge = service(spec("1e30"), Value::Null).into_deleted(project());
        assert_eq!(huge.unwrap().resources.cpu_millicores, i64::MAX);
        let unreadable = service(json!({"version": "17"}), Value::Null);
        assert_eq!(unreadable.into_deleted(project()), None);
    }

    #[test]
    fn a_recovered_database_is_only_an_existing_one() {
        for (uid, deleted) in [("u-1", 0), ("u-0", 1)] {
            let annotations = json!({ RECOVERED_FROM: uid });
            let recovered = postgres(json!({"name": "stats-db", "annotations": annotations}));
            let inventory = found(vec![recovered], vec![service(spec("1"), Value::Null)]);
            assert_eq!(inventory.databases.len(), 1);
            assert_eq!(inventory.deleted.len(), deleted, "{uid}");
        }
    }

    #[test]
    fn a_database_being_deleted_is_counted_once() {
        let deleting = || postgres(json!({"name": "stats-db", "deletionTimestamp": AT}));
        for services in [vec![], vec![service(spec("1"), Value::Null)]] {
            let inventory = found(vec![deleting()], services);
            assert!(inventory.databases.is_empty());
            assert_eq!(inventory.deleted.len(), 1);
            assert_eq!(inventory.deleted[0].recoverable_until, None);
        }
    }

    #[test]
    fn only_databases_are_deleted_databases() {
        let mut other = service(spec("1"), Value::Null);
        other.spec.source.kind = "Redis".to_owned();
        assert!(found(Vec::new(), vec![other]).deleted.is_empty());
    }
}
