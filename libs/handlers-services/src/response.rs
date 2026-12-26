use calada_core::domain::{
    person::Person,
    resources::ResourceKind,
    service::{
        AccessState, Availability, Backup, BackupSettings, Database, DatabaseDetails,
        DeletedDatabase, Endpoint, LastRequest, RefusalReason, RestoredFrom, Usage,
        connection::Connection,
    },
};
use calada_handlers::resources::ResourcesResponse;
use serde::Serialize;
use utoipa::ToSchema;

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
#[schema(as = Database)]
pub struct DatabaseResponse {
    kind: &'static str,
    project: String,
    name: String,
    version: String,
    copies: i64,
    ready_copies: i64,
    /// Of each copy
    resources: ResourcesResponse,
    /// `null` until the platform has measured the service
    #[schema(required)]
    usage: Option<UsageResponse>,
    availability: AvailabilityResponse,
    last_request: LastRequestResponse,
    backup: BackupResponse,
    created_at: String,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
#[schema(as = DatabaseDetails)]
pub struct DatabaseDetailsResponse {
    #[serde(flatten)]
    database: DatabaseResponse,
    /// `null` when the service was not created through Calada
    #[schema(required)]
    created_by: Option<CreatorResponse>,
    #[schema(required)]
    endpoint: Option<EndpointResponse>,
    /// `null` when nobody can open the database from their workstation
    #[schema(required)]
    connection: Option<ConnectionResponse>,
    access: AccessListResponse,
    backups: Vec<String>,
    backup_settings: BackupSettingsResponse,
    retain_days: i64,
    #[schema(required)]
    restored_from: Option<RestoredFromResponse>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
#[schema(as = Usage)]
pub struct UsageResponse {
    #[schema(required)]
    cpu: Option<String>,
    #[schema(required)]
    memory: Option<String>,
    #[schema(required)]
    storage: Option<String>,
    measured_at: String,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = Availability)]
pub enum AvailabilityResponse {
    Online,
    Starting,
    Failed,
    Unknown,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = LastRequest)]
pub struct LastRequestResponse {
    state: RequestState,
    #[schema(required)]
    reason: Option<ReasonResponse>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum RequestState {
    Pending,
    Applied,
    Refused,
    Unknown,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = RefusalReason)]
pub enum ReasonResponse {
    VersionNotAvailable,
    UpgradeNotAvailable,
    RestoreNotAvailable,
    NameTaken,
    RefusedByPlatform,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
#[schema(as = Backup)]
pub struct BackupResponse {
    state: BackupState,
    #[schema(required)]
    last_backup_at: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum BackupState {
    Confirmed,
    Missing,
    Unconfirmed,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = Creator)]
pub struct CreatorResponse {
    id: String,
    name: String,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = Endpoint)]
pub struct EndpointResponse {
    host: String,
    port: i64,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
#[schema(as = Connection)]
pub struct ConnectionResponse {
    host: String,
    port: i64,
    /// The name of the database in PostgreSQL
    database: &'static str,
    issuer: String,
    client_id: String,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = AccessList)]
pub struct AccessListResponse {
    state: AccessStateResponse,
    items: Vec<AccessResponse>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = AccessState)]
pub enum AccessStateResponse {
    Confirmed,
    Inactive,
    Unconfirmed,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = Access)]
pub struct AccessResponse {
    kind: String,
    id: String,
    name: String,
    role: String,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
#[schema(as = BackupSettings)]
pub struct BackupSettingsResponse {
    enabled: bool,
    schedule: String,
    retention_days: i64,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = RestoredFrom)]
pub struct RestoredFromResponse {
    name: String,
    #[schema(required)]
    at: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
#[schema(as = DeletedService)]
pub struct DeletedServiceResponse {
    kind: &'static str,
    project: String,
    name: String,
    version: String,
    copies: i64,
    resources: ResourcesResponse,
    deleted_at: String,
    #[schema(required)]
    recoverable_until: Option<String>,
}

impl From<DeletedDatabase> for DeletedServiceResponse {
    fn from(database: DeletedDatabase) -> Self {
        Self {
            kind: "database",
            project: database.project.to_string(),
            name: database.name,
            version: database.version,
            copies: database.copies,
            resources: database.resources.into(),
            deleted_at: database.deleted_at.to_string(),
            recoverable_until: database.recoverable_until.map(|at| at.to_string()),
        }
    }
}

impl From<Database> for DatabaseResponse {
    fn from(database: Database) -> Self {
        Self {
            kind: "database",
            project: database.project.to_string(),
            name: database.name,
            version: database.version,
            copies: database.copies,
            ready_copies: database.ready_copies,
            resources: database.resources.into(),
            usage: database.usage.map(Into::into),
            availability: database.availability.into(),
            last_request: database.last_request.into(),
            backup: database.backup.into(),
            created_at: database.created_at.to_string(),
        }
    }
}

impl From<DatabaseDetails> for DatabaseDetailsResponse {
    fn from(details: DatabaseDetails) -> Self {
        let mut database = details.database;
        let items = std::mem::take(&mut database.access.items);
        Self {
            created_by: details.created_by.map(Into::into),
            endpoint: database.endpoint.take().map(Into::into),
            connection: details.connection.map(Into::into),
            access: AccessListResponse {
                state: database.access.state.into(),
                items: items
                    .into_iter()
                    .zip(details.access_names)
                    .map(|(access, name)| AccessResponse {
                        kind: access.kind,
                        id: access.id,
                        name,
                        role: access.role,
                    })
                    .collect(),
            },
            backups: match &database.backup {
                Backup::Confirmed(last) => vec![last.to_string()],
                Backup::Missing(_) | Backup::Unconfirmed => Vec::new(),
            },
            backup_settings: database.backup_settings.clone().into(),
            retain_days: database.retain_days,
            restored_from: database.restored_from.take().map(Into::into),
            database: database.into(),
        }
    }
}

impl From<Usage> for UsageResponse {
    fn from(usage: Usage) -> Self {
        let format = |kind: ResourceKind, amount: Option<i64>| amount.map(|it| kind.format(it));
        Self {
            cpu: format(ResourceKind::Cpu, usage.cpu_millicores),
            memory: format(ResourceKind::Memory, usage.memory_mib),
            storage: format(ResourceKind::Storage, usage.storage_mib),
            measured_at: usage.measured_at.to_string(),
        }
    }
}

impl From<Availability> for AvailabilityResponse {
    fn from(availability: Availability) -> Self {
        match availability {
            Availability::Online => Self::Online,
            Availability::Starting => Self::Starting,
            Availability::Failed => Self::Failed,
            Availability::Unknown => Self::Unknown,
        }
    }
}

impl From<LastRequest> for LastRequestResponse {
    fn from(request: LastRequest) -> Self {
        let (state, reason) = match request {
            LastRequest::Pending => (RequestState::Pending, None),
            LastRequest::Applied => (RequestState::Applied, None),
            LastRequest::Refused(reason) => (RequestState::Refused, Some(reason.into())),
            LastRequest::Unknown => (RequestState::Unknown, None),
        };
        Self { state, reason }
    }
}

impl From<RefusalReason> for ReasonResponse {
    fn from(reason: RefusalReason) -> Self {
        match reason {
            RefusalReason::VersionNotAvailable => Self::VersionNotAvailable,
            RefusalReason::UpgradeNotAvailable => Self::UpgradeNotAvailable,
            RefusalReason::RestoreNotAvailable => Self::RestoreNotAvailable,
            RefusalReason::NameTaken => Self::NameTaken,
            RefusalReason::RefusedByPlatform => Self::RefusedByPlatform,
        }
    }
}

impl From<Backup> for BackupResponse {
    fn from(backup: Backup) -> Self {
        let (state, last) = match backup {
            Backup::Confirmed(last) => (BackupState::Confirmed, Some(last)),
            Backup::Missing(last) => (BackupState::Missing, last),
            Backup::Unconfirmed => (BackupState::Unconfirmed, None),
        };
        Self {
            state,
            last_backup_at: last.map(|at| at.to_string()),
        }
    }
}

impl From<Person> for CreatorResponse {
    fn from(person: Person) -> Self {
        Self {
            id: person.id.to_string(),
            name: person.name,
        }
    }
}

impl From<Endpoint> for EndpointResponse {
    fn from(endpoint: Endpoint) -> Self {
        Self {
            host: endpoint.host,
            port: endpoint.port,
        }
    }
}

impl From<Connection> for ConnectionResponse {
    fn from(connection: Connection) -> Self {
        Self {
            host: connection.endpoint.host,
            port: connection.endpoint.port,
            database: connection.database,
            issuer: connection.issuer,
            client_id: connection.client_id,
        }
    }
}

impl From<AccessState> for AccessStateResponse {
    fn from(state: AccessState) -> Self {
        match state {
            AccessState::Confirmed => Self::Confirmed,
            AccessState::Inactive => Self::Inactive,
            AccessState::Unconfirmed => Self::Unconfirmed,
        }
    }
}

impl From<BackupSettings> for BackupSettingsResponse {
    fn from(settings: BackupSettings) -> Self {
        Self {
            enabled: settings.enabled,
            schedule: settings.schedule,
            retention_days: settings.retention_days,
        }
    }
}

impl From<RestoredFrom> for RestoredFromResponse {
    fn from(source: RestoredFrom) -> Self {
        Self {
            name: source.name,
            at: source.at.map(|at| at.to_string()),
        }
    }
}
