pub mod access;
pub mod change;
pub mod connection;
pub mod creation;
pub mod ports;

use calada_common::CoreError;
use jiff::Timestamp;
use serde_json::Value;
use uuid::Uuid;

use self::{access::Beneficiary, connection::Connection};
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
    pub external_endpoint: Option<Endpoint>,
    pub access: AccessList,
    pub backup_settings: BackupSettings,
    pub retain_days: i64,
    pub restored_from: Option<RestoredFrom>,
    /// Changes each time the platform writes the database
    pub revision: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeletedDatabase {
    pub project: Identifier,
    pub name: String,
    pub version: String,
    pub copies: i64,
    pub resources: Resources,
    pub deleted_at: Timestamp,
    pub recoverable_until: Option<Timestamp>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Inventory {
    pub databases: Vec<Database>,
    pub deleted: Vec<DeletedDatabase>,
}

/// A database, with the names of the people it mentions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatabaseDetails {
    pub database: Database,
    pub created_by: Option<Person>,
    pub access_names: Vec<String>,
    pub connection: Option<Connection>,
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
    pub restore_from: Option<RestoreFrom>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoreFrom {
    pub name: Identifier,
    pub at: Option<Timestamp>,
}

/// What to replace. `None` does not change.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DatabasePatch {
    /// Of each copy
    pub resources: Option<Resources>,
    pub copies: Option<i64>,
    pub backup_settings: Option<BackupSettings>,
    pub retain_days: Option<i64>,
    pub access: Option<Vec<Access>>,
}

/// What makes a resource recognizable as the result of one creation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreationMark {
    pub id: Uuid,
    pub actor: PersonId,
}

impl Access {
    pub fn new(beneficiary: &Beneficiary, role: &str) -> Self {
        Self {
            kind: beneficiary.kind().as_str().to_owned(),
            id: beneficiary.id().to_owned(),
            role: role.to_owned(),
        }
    }

    pub fn is_of(&self, beneficiary: &Beneficiary) -> bool {
        self.kind == beneficiary.kind().as_str() && self.id == beneficiary.id()
    }
}

impl Database {
    pub fn total(&self) -> Resources {
        self.resources.times(self.copies)
    }

    fn fields(&self) -> Vec<(&'static str, Value)> {
        let mut fields = vec![("/version", self.version.as_str().into())];
        fields.extend(resource_fields(&self.resources));
        fields.push(("/copies", self.copies.into()));
        fields.extend(backup_fields(&self.backup_settings));
        fields.push(("/retainDays", self.retain_days.into()));
        fields
    }

    pub fn recovery(&self) -> Vec<Change> {
        let mut changes = vec![Change::set("/version", self.version.as_str())];
        let resources = resource_fields(&self.resources).into_iter();
        changes.extend(resources.map(|(path, after)| Change::set(path, after)));
        changes.push(Change::set("/copies", self.copies));
        changes
    }

    pub fn removal(&self) -> Vec<Change> {
        let fields = self.fields().into_iter();
        fields
            .map(|(path, before)| Change::between(path, before, Value::Null))
            .collect()
    }
}

impl DeletedDatabase {
    pub fn total(&self) -> Resources {
        self.resources.times(self.copies)
    }
}

impl CreateDatabase {
    pub fn total(&self) -> Resources {
        self.resources.times(self.copies)
    }

    pub fn changes(&self) -> Vec<Change> {
        let mut changes = vec![
            Change::set("/name", self.name.as_str()),
            Change::set("/version", self.version.as_str()),
        ];
        let whole = DatabasePatch {
            resources: Some(self.resources),
            copies: Some(self.copies),
            backup_settings: Some(self.backup_settings.clone()),
            retain_days: Some(self.retain_days),
            access: None,
        };
        changes.extend(whole.requested());
        if let Some(source) = &self.restore_from {
            changes.push(Change::set("/restoreFrom/name", source.name.as_str()));
            let at = source
                .at
                .map(|at| Change::set("/restoreFrom/at", at.to_string()));
            changes.extend(at);
        }
        changes
    }
}

impl DatabasePatch {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Without the accesses, which have their own audit entries.
    fn fields(&self) -> Vec<(&'static str, Value)> {
        let mut fields = Vec::new();
        fields.extend(self.resources.iter().flat_map(resource_fields));
        fields.extend(self.copies.map(|copies| ("/copies", copies.into())));
        fields.extend(self.backup_settings.iter().flat_map(backup_fields));
        fields.extend(self.retain_days.map(|days| ("/retainDays", days.into())));
        fields
    }

    /// What is asked for, when what it replaces is not known.
    pub fn requested(&self) -> Vec<Change> {
        let fields = self.fields().into_iter();
        fields
            .map(|(path, after)| Change::set(path, after))
            .collect()
    }

    /// Only what differs.
    pub fn changes(&self, current: &Database) -> Vec<Change> {
        let current = current.fields();
        let before = |path: &str| {
            let found = current.iter().find(|(known, _)| *known == path);
            found.map_or(Value::Null, |(_, value)| value.clone())
        };
        self.fields()
            .into_iter()
            .map(|(path, after)| Change::between(path, before(path), after))
            .filter(|change| change.before != change.after)
            .collect()
    }

    pub fn is_applied_to(&self, database: &Database) -> bool {
        let access = self.access.as_ref();
        self.changes(database).is_empty()
            && access.is_none_or(|items| *items == database.access.items)
    }
}

fn resource_fields(resources: &Resources) -> [(&'static str, Value); 3] {
    let amount = |kind: ResourceKind| Value::from(kind.format(resources.get(kind)));
    [
        ("/resources/cpu", amount(ResourceKind::Cpu)),
        ("/resources/memory", amount(ResourceKind::Memory)),
        ("/resources/storage", amount(ResourceKind::Storage)),
    ]
}

fn backup_fields(settings: &BackupSettings) -> [(&'static str, Value); 3] {
    [
        ("/backupSettings/enabled", settings.enabled.into()),
        (
            "/backupSettings/schedule",
            settings.schedule.as_str().into(),
        ),
        (
            "/backupSettings/retentionDays",
            settings.retention_days.into(),
        ),
    ]
}

pub fn name_taken(name: &Identifier) -> CoreError {
    let message = format!("A service of the project already uses the name {name}.");
    CoreError::NameTaken(calada_common::TakenBy::Service, message)
}
