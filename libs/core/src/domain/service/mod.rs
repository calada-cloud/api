pub mod creation;
pub mod ports;

use calada_common::CoreError;
use jiff::Timestamp;
use uuid::Uuid;

use super::{
    audit::Change,
    identifier::Identifier,
    person::{Person, PersonId},
    resources::{ResourceKind, Resources},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Database {
    pub project: Identifier,
    /// Kubernetes accepts more names than Calada gives.
    pub name: String,
    pub version: String,
    pub copies: i64,
    pub ready_copies: i64,
    /// Of each copy
    pub resources: Resources,
    pub usage: Option<Usage>,
    pub availability: Availability,
    pub last_request: LastRequest,
    pub backup: Backup,
    pub created_at: Timestamp,
    pub created_by: Option<PersonId>,
    pub endpoint: Option<Endpoint>,
    pub access: AccessList,
    pub backup_settings: BackupSettings,
    pub retain_days: i64,
    pub restored_from: Option<RestoredFrom>,
}

/// A database, with the names of the people it mentions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatabaseDetails {
    pub database: Database,
    pub created_by: Option<Person>,
    pub access_names: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Usage {
    pub cpu_millicores: Option<i64>,
    pub memory_mib: Option<i64>,
    pub storage_mib: Option<i64>,
    pub measured_at: Timestamp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Availability {
    Online,
    Starting,
    Failed,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LastRequest {
    Pending,
    Applied,
    Refused(RefusalReason),
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefusalReason {
    VersionNotAvailable,
    UpgradeNotAvailable,
    RestoreNotAvailable,
    NameTaken,
    RefusedByPlatform,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Backup {
    Confirmed(Timestamp),
    Missing(Option<Timestamp>),
    Unconfirmed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    pub host: String,
    pub port: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessList {
    pub state: AccessState,
    pub items: Vec<Access>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccessState {
    Confirmed,
    Inactive,
    Unconfirmed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Access {
    pub kind: String,
    pub id: String,
    pub role: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupSettings {
    pub enabled: bool,
    pub schedule: String,
    pub retention_days: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoredFrom {
    pub name: String,
    pub at: Option<Timestamp>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateDatabase {
    pub name: Identifier,
    pub version: String,
    /// Of each copy
    pub resources: Resources,
    pub copies: i64,
    pub backup_settings: BackupSettings,
    pub retain_days: i64,
}

/// What makes a resource recognizable as the result of one creation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreationMark {
    pub id: Uuid,
    pub actor: PersonId,
}

impl Database {
    pub fn total(&self) -> Resources {
        self.resources.times(self.copies)
    }
}

impl CreateDatabase {
    pub fn total(&self) -> Resources {
        self.resources.times(self.copies)
    }

    pub fn changes(&self) -> Vec<Change> {
        let amount = |kind: ResourceKind| kind.format(self.resources.get(kind));
        vec![
            Change::set("/name", self.name.as_str()),
            Change::set("/version", self.version.as_str()),
            Change::set("/resources/cpu", amount(ResourceKind::Cpu)),
            Change::set("/resources/memory", amount(ResourceKind::Memory)),
            Change::set("/resources/storage", amount(ResourceKind::Storage)),
            Change::set("/copies", self.copies),
            Change::set("/backupSettings/enabled", self.backup_settings.enabled),
            Change::set(
                "/backupSettings/schedule",
                self.backup_settings.schedule.as_str(),
            ),
            Change::set(
                "/backupSettings/retentionDays",
                self.backup_settings.retention_days,
            ),
            Change::set("/retainDays", self.retain_days),
        ]
    }
}

pub fn name_taken(name: &Identifier) -> CoreError {
    let message = format!("A service of the project already uses the name {name}.");
    CoreError::NameTaken(calada_common::TakenBy::Service, message)
}
