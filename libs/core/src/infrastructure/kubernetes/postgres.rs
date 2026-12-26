//! The `Postgres` resource of the `contracts` repository, and what it means for Calada.

use std::collections::BTreeMap;

use k8s_openapi::apimachinery::pkg::apis::meta::v1::{Condition, Time};
use kube::{CustomResource, ResourceExt};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::domain::{
    identifier::Identifier,
    person::PersonId,
    resources::{ResourceKind, Resources},
    service::{
        Access, AccessList, AccessState, Availability, Backup, BackupSettings, CreateDatabase,
        CreationMark, Database, DatabasePatch, Endpoint, LastRequest, RefusalReason, RestoreFrom,
        RestoredFrom, Usage,
    },
};

const CREATION: &str = "calada.cloud/creation";
const CREATED_BY: &str = "calada.cloud/created-by";

#[derive(CustomResource, Clone, Debug, Deserialize, Serialize)]
#[kube(
    group = "calada.cloud",
    version = "v1alpha1",
    kind = "Postgres",
    plural = "postgreses",
    namespaced,
    status = "PostgresStatus",
    schema = "disabled"
)]
#[serde(rename_all = "camelCase")]
pub struct PostgresSpec {
    version: String,
    #[serde(default = "one")]
    replicas: i64,
    resources: ResourcesSpec,
    #[serde(default)]
    backup: BackupSpec,
    #[serde(default)]
    deletion: DeletionSpec,
    #[serde(skip_serializing_if = "Option::is_none")]
    restore_from: Option<RestoreFromSpec>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    access: Vec<AccessSpec>,
}

fn one() -> i64 {
    1
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct ResourcesSpec {
    cpu: String,
    memory: String,
    storage: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
struct BackupSpec {
    enabled: bool,
    schedule: String,
    retention_days: i64,
}

impl Default for BackupSpec {
    fn default() -> Self {
        Self {
            enabled: true,
            schedule: "0 3 * * *".into(),
            retention_days: 14,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
struct DeletionSpec {
    retain_days: i64,
}

impl Default for DeletionSpec {
    fn default() -> Self {
        Self { retain_days: 7 }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct RestoreFromSpec {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    at: Option<Time>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct AccessSpec {
    kind: String,
    name: String,
    role: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PostgresStatus {
    observed_generation: Option<i64>,
    conditions: Vec<Condition>,
    endpoint: Option<EndpointStatus>,
    external_endpoint: Option<EndpointStatus>,
    usage: Option<UsageStatus>,
    version: Option<String>,
    ready_replicas: Option<i64>,
    last_backup_at: Option<Time>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
struct EndpointStatus {
    host: Option<String>,
    port: Option<i64>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
struct UsageStatus {
    cpu: Option<String>,
    memory: Option<String>,
    storage: Option<String>,
    measured_at: Option<Time>,
}

impl EndpointStatus {
    fn complete(self) -> Option<Endpoint> {
        let (host, port) = self.host.zip(self.port)?;
        Some(Endpoint { host, port })
    }
}

enum Said<'a> {
    Yes,
    No(&'a str),
    Nothing,
}

impl PostgresStatus {
    fn says(&self, kind: &str) -> Said<'_> {
        let condition = self.conditions.iter().find(|found| found.type_ == kind);
        match condition.map(|found| (found.status.as_str(), found.reason.as_str())) {
            Some(("True", _)) => Said::Yes,
            Some(("False", reason)) => Said::No(reason),
            _ => Said::Nothing,
        }
    }

    fn availability(&self) -> Availability {
        match self.says("Ready") {
            Said::Yes => Availability::Online,
            Said::No("Starting") => Availability::Starting,
            Said::No(_) => Availability::Failed,
            Said::Nothing => Availability::Unknown,
        }
    }

    fn last_request(&self, generation: Option<i64>) -> LastRequest {
        let accepted = self
            .conditions
            .iter()
            .find(|found| found.type_ == "Accepted");
        let seen = accepted
            .and_then(|accepted| accepted.observed_generation)
            .or(self.observed_generation);
        if seen < generation {
            return LastRequest::Pending;
        }
        match self.says("Accepted") {
            Said::Yes => LastRequest::Applied,
            Said::No(reason) => LastRequest::Refused(match reason {
                "VersionNotSupported" => RefusalReason::VersionNotAvailable,
                "UpgradeNotSupported" => RefusalReason::UpgradeNotAvailable,
                "RestoreNotSupported"
                | "RestoreSourceNotFound"
                | "NoBackupToRestore"
                | "RestoreVersionMismatch"
                | "RestoreStorageUnavailable"
                | "RestoreWouldOverwrite" => RefusalReason::RestoreNotAvailable,
                "NameTaken" => RefusalReason::NameTaken,
                _ => RefusalReason::RefusedByPlatform,
            }),
            Said::Nothing => LastRequest::Unknown,
        }
    }

    fn backup(&self, enabled: bool) -> Backup {
        let last = self.last_backup_at.as_ref().map(|at| at.0);
        match (self.says("BackedUp"), last) {
            (Said::No(_), last) => Backup::Missing(last),
            (_, last) if !enabled => Backup::Missing(last),
            (Said::Yes, Some(last)) => Backup::Confirmed(last),
            (Said::Yes, None) | (Said::Nothing, _) => Backup::Unconfirmed,
        }
    }

    fn access(&self) -> AccessState {
        match self.says("AccessGranted") {
            Said::Yes => AccessState::Confirmed,
            Said::No(_) => AccessState::Inactive,
            Said::Nothing => AccessState::Unconfirmed,
        }
    }

    fn usage(&self) -> Option<Usage> {
        let usage = self.usage.as_ref()?;
        let amount = |kind: ResourceKind, quantity: &Option<String>| {
            quantity.as_deref().and_then(|text| kind.parse(text).ok())
        };
        Some(Usage {
            cpu_millicores: amount(ResourceKind::Cpu, &usage.cpu),
            memory_mib: amount(ResourceKind::Memory, &usage.memory),
            storage_mib: amount(ResourceKind::Storage, &usage.storage),
            measured_at: usage.measured_at.as_ref()?.0,
        })
    }
}

impl Postgres {
    pub fn requested(database: &CreateDatabase, mark: &CreationMark) -> Self {
        let spec = PostgresSpec {
            version: database.version.clone(),
            replicas: database.copies,
            resources: ResourcesSpec::from(&database.resources),
            backup: BackupSpec::from(&database.backup_settings),
            deletion: DeletionSpec {
                retain_days: database.retain_days,
            },
            restore_from: database.restore_from.as_ref().map(RestoreFromSpec::from),
            access: Vec::new(),
        };
        let mut postgres = Self::new(database.name.as_str(), spec);
        postgres.metadata.annotations = Some(BTreeMap::from([
            (CREATION.to_owned(), mark.id.to_string()),
            (CREATED_BY.to_owned(), mark.actor.to_string()),
        ]));
        postgres
    }

    /// A merge patch, refused by Kubernetes when `revision` is not the latest one.
    pub fn change(revision: Option<&str>, patch: &DatabasePatch) -> Value {
        let mut spec = Map::new();
        if let Some(resources) = &patch.resources {
            spec.insert("resources".into(), json!(ResourcesSpec::from(resources)));
        }
        if let Some(copies) = patch.copies {
            spec.insert("replicas".into(), json!(copies));
        }
        if let Some(settings) = &patch.backup_settings {
            spec.insert("backup".into(), json!(BackupSpec::from(settings)));
        }
        if let Some(retain_days) = patch.retain_days {
            spec.insert("deletion".into(), json!(DeletionSpec { retain_days }));
        }
        if let Some(accesses) = &patch.access {
            let accesses = accesses.iter().map(AccessSpec::from).collect::<Vec<_>>();
            spec.insert("access".into(), json!(accesses));
        }
        json!({"metadata": {"resourceVersion": revision}, "spec": spec})
    }

    pub fn comes_from(&self, creation: uuid::Uuid) -> bool {
        let mark = self.annotations().get(CREATION);
        mark.is_some_and(|mark| *mark == creation.to_string())
    }

    pub fn into_database(self, project: Identifier) -> Database {
        let name = self.name_any();
        let created_by = self.annotations().get(CREATED_BY).cloned();
        let created_at = self.creation_timestamp().map(|at| at.0).unwrap_or_default();
        let generation = self.metadata.generation;
        let revision = self.metadata.resource_version.clone();
        let mut status = self.status.unwrap_or_default();
        let spec = self.spec;
        // The CRD validates quantities, so this one is only too large to be counted: it must
        // fill the quota rather than be ignored.
        let amount = |kind: ResourceKind, text: &str| kind.parse(text).unwrap_or(i64::MAX);
        Database {
            project,
            name,
            copies: spec.replicas,
            ready_copies: status.ready_replicas.unwrap_or(0),
            resources: Resources {
                cpu_millicores: amount(ResourceKind::Cpu, &spec.resources.cpu),
                memory_mib: amount(ResourceKind::Memory, &spec.resources.memory),
                storage_mib: amount(ResourceKind::Storage, &spec.resources.storage),
            },
            usage: status.usage(),
            availability: status.availability(),
            last_request: status.last_request(generation),
            backup: status.backup(spec.backup.enabled),
            created_at,
            created_by: created_by.and_then(|id| PersonId::try_from(id).ok()),
            endpoint: status.endpoint.take().and_then(EndpointStatus::complete),
            external_endpoint: status
                .external_endpoint
                .take()
                .and_then(EndpointStatus::complete),
            access: AccessList {
                state: status.access(),
                items: spec.access.into_iter().map(Access::from).collect(),
            },
            backup_settings: BackupSettings {
                enabled: spec.backup.enabled,
                schedule: spec.backup.schedule,
                retention_days: spec.backup.retention_days,
            },
            retain_days: spec.deletion.retain_days,
            restored_from: spec.restore_from.map(|source| RestoredFrom {
                name: source.name,
                at: source.at.map(|at| at.0),
            }),
            revision,
            version: status.version.unwrap_or(spec.version),
        }
    }
}

impl From<&Resources> for ResourcesSpec {
    fn from(resources: &Resources) -> Self {
        let amount = |kind: ResourceKind| kind.format(resources.get(kind));
        Self {
            cpu: amount(ResourceKind::Cpu),
            memory: amount(ResourceKind::Memory),
            storage: amount(ResourceKind::Storage),
        }
    }
}

impl From<&RestoreFrom> for RestoreFromSpec {
    fn from(source: &RestoreFrom) -> Self {
        Self {
            name: source.name.to_string(),
            at: source.at.map(Time),
        }
    }
}

impl From<&BackupSettings> for BackupSpec {
    fn from(settings: &BackupSettings) -> Self {
        Self {
            enabled: settings.enabled,
            schedule: settings.schedule.clone(),
            retention_days: settings.retention_days,
        }
    }
}

impl From<&Access> for AccessSpec {
    fn from(access: &Access) -> Self {
        Self {
            kind: access.kind.clone(),
            name: access.id.clone(),
            role: access.role.clone(),
        }
    }
}

impl From<AccessSpec> for Access {
    fn from(access: AccessSpec) -> Self {
        Self {
            kind: access.kind,
            id: access.name,
            role: access.role,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: &str = "2026-12-25T03:00:00Z";

    fn database(status: Value) -> Database {
        database_with(json!({}), status)
    }

    fn database_with(spec: Value, status: Value) -> Database {
        let mut resource = json!({
            "apiVersion": "calada.cloud/v1alpha1",
            "kind": "Postgres",
            "metadata": {
                "name": "boutique-db", "namespace": "boutique", "generation": 2,
                "creationTimestamp": "2026-12-24T09:12:00Z",
            },
            "spec": {
                "version": "18",
                "resources": {"cpu": "0.5", "memory": "4096Mi", "storage": "50Gi"},
            },
        });
        for (name, value) in spec.as_object().unwrap() {
            resource["spec"][name] = value.clone();
        }
        if !status.is_null() {
            resource["status"] = status;
        }
        let project = Identifier::try_from("boutique".to_owned()).unwrap();
        let postgres = serde_json::from_value::<Postgres>(resource).unwrap();
        postgres.into_database(project)
    }

    fn condition(kind: &str, status: &str, reason: &str, generation: i64) -> Value {
        json!({
            "type": kind, "status": status, "reason": reason, "message": "",
            "lastTransitionTime": AT, "observedGeneration": generation,
        })
    }

    fn conditions(conditions: &[Value]) -> Value {
        json!({"observedGeneration": 2, "conditions": conditions})
    }

    #[test]
    fn ready_says_whether_the_database_is_online() {
        for (status, expected) in [
            (Value::Null, Availability::Unknown),
            (json!({"observedGeneration": 2}), Availability::Unknown),
            (
                conditions(&[condition("Ready", "True", "Running", 2)]),
                Availability::Online,
            ),
            (
                conditions(&[condition("Ready", "True", "Running", 1)]),
                Availability::Online,
            ),
            (
                conditions(&[condition("Ready", "False", "Starting", 2)]),
                Availability::Starting,
            ),
            (
                conditions(&[condition("Ready", "False", "RefusedByEngine", 2)]),
                Availability::Failed,
            ),
            (
                conditions(&[condition("Ready", "Unknown", "Lost", 2)]),
                Availability::Unknown,
            ),
        ] {
            assert_eq!(database(status.clone()).availability, expected, "{status}");
        }
    }

    #[test]
    fn accepted_says_what_became_of_the_last_request() {
        let refused = |reason| conditions(&[condition("Accepted", "False", reason, 2)]);
        for (status, expected) in [
            (Value::Null, LastRequest::Pending),
            (json!({"observedGeneration": 2}), LastRequest::Unknown),
            (
                conditions(&[condition("Accepted", "True", "Applied", 2)]),
                LastRequest::Applied,
            ),
            (
                conditions(&[condition("Accepted", "True", "Applied", 1)]),
                LastRequest::Pending,
            ),
            (
                refused("VersionNotSupported"),
                LastRequest::Refused(RefusalReason::VersionNotAvailable),
            ),
            (
                refused("UpgradeNotSupported"),
                LastRequest::Refused(RefusalReason::UpgradeNotAvailable),
            ),
            (
                refused("RestoreNotSupported"),
                LastRequest::Refused(RefusalReason::RestoreNotAvailable),
            ),
            (
                refused("RestoreSourceNotFound"),
                LastRequest::Refused(RefusalReason::RestoreNotAvailable),
            ),
            (
                refused("NoBackupToRestore"),
                LastRequest::Refused(RefusalReason::RestoreNotAvailable),
            ),
            (
                refused("RestoreVersionMismatch"),
                LastRequest::Refused(RefusalReason::RestoreNotAvailable),
            ),
            (
                refused("RestoreStorageUnavailable"),
                LastRequest::Refused(RefusalReason::RestoreNotAvailable),
            ),
            (
                refused("RestoreWouldOverwrite"),
                LastRequest::Refused(RefusalReason::RestoreNotAvailable),
            ),
            (
                refused("NameTaken"),
                LastRequest::Refused(RefusalReason::NameTaken),
            ),
            (
                refused("SomethingNew"),
                LastRequest::Refused(RefusalReason::RefusedByPlatform),
            ),
        ] {
            assert_eq!(database(status.clone()).last_request, expected, "{status}");
        }
    }

    #[test]
    fn a_refused_change_leaves_a_running_database_online() {
        let database = database(conditions(&[
            condition("Ready", "True", "Running", 2),
            condition("Accepted", "False", "RefusedByEngine", 2),
        ]));
        assert_eq!(database.availability, Availability::Online);
        let refused = LastRequest::Refused(RefusalReason::RefusedByPlatform);
        assert_eq!(database.last_request, refused);
    }

    #[test]
    fn a_backup_is_confirmed_only_by_the_platform() {
        let at = AT.parse().unwrap();
        let backed_up = |status: &str, last: Option<&str>| {
            let mut answer = conditions(&[condition("BackedUp", status, "Any", 2)]);
            answer["lastBackupAt"] = json!(last);
            answer
        };
        for (status, expected) in [
            (Value::Null, Backup::Unconfirmed),
            (json!({"lastBackupAt": AT}), Backup::Unconfirmed),
            (backed_up("True", Some(AT)), Backup::Confirmed(at)),
            (backed_up("True", None), Backup::Unconfirmed),
            (backed_up("False", None), Backup::Missing(None)),
            (backed_up("False", Some(AT)), Backup::Missing(Some(at))),
        ] {
            assert_eq!(database(status.clone()).backup, expected, "{status}");
        }
        let turned_off = json!({"backup": {"enabled": false}});
        assert_eq!(
            database_with(turned_off, Value::Null).backup,
            Backup::Missing(None)
        );
    }

    #[test]
    fn accesses_that_have_no_effect_are_inactive() {
        for (status, expected) in [
            ("True", AccessState::Confirmed),
            ("False", AccessState::Inactive),
            ("Unknown", AccessState::Unconfirmed),
        ] {
            let status = conditions(&[condition("AccessGranted", status, "Any", 2)]);
            assert_eq!(database(status).access.state, expected);
        }
        assert_eq!(database(Value::Null).access.state, AccessState::Unconfirmed);
    }

    #[test]
    fn a_resource_without_a_status_has_no_invented_value() {
        let database = database(Value::Null);
        assert_eq!(database.copies, 1);
        assert_eq!(database.ready_copies, 0);
        assert_eq!(database.usage, None);
        assert_eq!(database.endpoint, None);
        assert_eq!(database.created_by, None);
        assert_eq!(database.resources.cpu_millicores, 500);
        assert_eq!(database.resources.memory_mib, 4096);
        assert_eq!(database.retain_days, 7);
    }

    #[test]
    fn half_an_address_is_no_address() {
        let outside = |status| database(json!({ "externalEndpoint": status })).external_endpoint;
        let host = "boutique-db.boutique.db.example.org";
        assert_eq!(outside(json!({ "host": host })), None);
        assert_eq!(outside(json!({"port": 5432})), None);
        let whole = Endpoint {
            host: host.to_owned(),
            port: 5432,
        };
        assert_eq!(outside(json!({"host": host, "port": 5432})), Some(whole));
    }

    #[test]
    fn the_running_version_wins_over_the_requested_one() {
        assert_eq!(database(json!({"version": "17"})).version, "17");
    }

    #[test]
    fn usage_keeps_what_was_measured() {
        let measured =
            json!({"usage": {"cpu": "120m", "memory": "1843Mi", "storage": "?", "measuredAt": AT}});
        let usage = database(measured).usage.unwrap();
        assert_eq!(usage.cpu_millicores, Some(120));
        assert_eq!(usage.memory_mib, Some(1843));
        assert_eq!(usage.storage_mib, None);
        assert_eq!(database(json!({"usage": {"cpu": "120m"}})).usage, None);
    }
}
