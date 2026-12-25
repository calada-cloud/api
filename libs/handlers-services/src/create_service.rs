use axum::{Extension, Json, extract::State, http::StatusCode};
use calada_common::CoreError;
use calada_core::domain::{
    identifier::Identifier,
    person::Caller,
    resources::{ResourceKind, Resources},
    service::{BackupSettings, CreateDatabase},
};
use calada_handlers::{
    ApiError, ApiErrorResponse, AppState,
    body::{Body, Problems},
};
use serde::Deserialize;
use utoipa::ToSchema;

use crate::{ServicesPath, identifier, response::DatabaseDetailsResponse};

const VERSIONS: [&str; 2] = ["17", "18"];
const SCHEDULE_MAX_LENGTH: usize = 64;

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schema(as = CreateDatabase)]
pub struct CreateDatabaseRequest {
    #[allow(dead_code)]
    kind: ServiceKind,
    name: String,
    version: String,
    resources: ResourcesRequest,
    #[serde(default = "one_copy")]
    #[schema(default = 1, minimum = 1, maximum = 5)]
    copies: i64,
    #[serde(default)]
    #[schema(required = false)]
    backup_settings: BackupSettingsRequest,
    #[serde(default = "one_week")]
    #[schema(default = 7, minimum = 0, maximum = 90)]
    retain_days: i64,
    restore_from: Option<RestoreFromRequest>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ServiceKind {
    Database,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ResourcesRequest {
    cpu: String,
    memory: String,
    storage: String,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
#[schema(as = NewBackupSettings)]
pub struct BackupSettingsRequest {
    enabled: bool,
    schedule: String,
    #[schema(minimum = 1, maximum = 365)]
    retention_days: i64,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = RestoreFrom)]
#[allow(dead_code)]
pub struct RestoreFromRequest {
    name: String,
    at: Option<String>,
}

fn one_copy() -> i64 {
    1
}

fn one_week() -> i64 {
    7
}

impl Default for BackupSettingsRequest {
    fn default() -> Self {
        Self {
            enabled: true,
            schedule: "0 3 * * *".into(),
            retention_days: 14,
        }
    }
}

fn between(least: i64, most: i64, value: i64) -> Result<i64, String> {
    let valid = (least..=most).contains(&value);
    valid
        .then_some(value)
        .ok_or_else(|| format!("Use a number from {least} to {most}."))
}

fn version(version: String) -> Result<String, &'static str> {
    let known = VERSIONS.contains(&version.as_str());
    known.then_some(version).ok_or("Use \"17\" or \"18\".")
}

fn schedule(schedule: String) -> Result<String, &'static str> {
    let fields = schedule.split(' ');
    let valid = schedule.len() <= SCHEDULE_MAX_LENGTH
        && fields.clone().count() == 5
        && fields
            .clone()
            .all(|field| !field.is_empty() && !field.contains(char::is_whitespace));
    valid
        .then_some(schedule)
        .ok_or("Use a cron expression with five fields, for example \"0 3 * * *\".")
}

fn amount(kind: ResourceKind, quantity: &str) -> Result<i64, String> {
    match kind.parse(quantity) {
        // Kubernetes reads a limit of 0 as no limit.
        Ok(0) => Err("Use more than 0.".into()),
        result => result.map_err(|problem| problem.to_string()),
    }
}

impl TryFrom<CreateDatabaseRequest> for CreateDatabase {
    type Error = CoreError;

    fn try_from(request: CreateDatabaseRequest) -> Result<Self, Self::Error> {
        let mut problems = Problems::default();
        if request.restore_from.is_some() {
            let refusal: Result<(), _> = Err("Restoring a backup is not available yet.");
            problems.check("/restoreFrom", refusal);
        }
        let ResourcesRequest {
            cpu,
            memory,
            storage,
        } = request.resources;
        let backup = request.backup_settings;
        let name = problems.check("/name", Identifier::try_from(request.name));
        let version = problems.check("/version", version(request.version));
        let cpu = problems.check("/resources/cpu", amount(ResourceKind::Cpu, &cpu));
        let memory = problems.check("/resources/memory", amount(ResourceKind::Memory, &memory));
        let storage = problems.check(
            "/resources/storage",
            amount(ResourceKind::Storage, &storage),
        );
        let copies = problems.check("/copies", between(1, 5, request.copies));
        let schedule = problems.check("/backupSettings/schedule", schedule(backup.schedule));
        let retention_days = problems.check(
            "/backupSettings/retentionDays",
            between(1, 365, backup.retention_days),
        );
        let retain_days = problems.check("/retainDays", between(0, 90, request.retain_days));
        problems.into_result()?;

        let read = || {
            Some(Self {
                name: name?,
                version: version?,
                resources: Resources {
                    cpu_millicores: cpu?,
                    memory_mib: memory?,
                    storage_mib: storage?,
                },
                copies: copies?,
                backup_settings: BackupSettings {
                    enabled: backup.enabled,
                    schedule: schedule?,
                    retention_days: retention_days?,
                },
                retain_days: retain_days?,
            })
        };
        read().ok_or_else(|| CoreError::Internal("a problem was not reported".into()))
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/projects/{project}/services",
    operation_id = "createService",
    tag = crate::TAG,
    params(("project" = String, Path)),
    security(("bearer" = [])),
    request_body = CreateDatabaseRequest,
    responses(
        (status = 201, description = "The service, which starts", body = DatabaseDetailsResponse),
        (status = 400, description = "A field is missing, unknown or malformed", body = ApiErrorResponse),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 403, description = "Viewers do not create services", body = ApiErrorResponse),
        (status = 404, description = "The project does not exist, or the caller is not in its team", body = ApiErrorResponse),
        (status = 409, description = "The name is taken, or the quota or the maximum is exceeded", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    ServicesPath { project }: ServicesPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Body(request): Body<CreateDatabaseRequest>,
) -> Result<(StatusCode, Json<DatabaseDetailsResponse>), ApiError> {
    let project = identifier(project)?;
    let command = CreateDatabase::try_from(request)?;
    // A client that hangs up must not interrupt a creation half-way.
    let creation = tokio::spawn(async move {
        let usecase = state.usecase;
        usecase.create_database(&caller, &project, command).await
    });
    let database = creation
        .await
        .map_err(|error| CoreError::Internal(format!("creating a database: {error}")))??;
    Ok((StatusCode::CREATED, Json(database.into())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_schedule_has_five_fields() {
        for valid in ["0 3 * * *", "*/5 0-6 1,15 * MON"] {
            assert!(schedule(valid.into()).is_ok(), "{valid}");
        }
        for invalid in [
            "",
            "0 3 * *",
            "0 3 * * * *",
            "0  3 * *",
            "0 3 * * \n",
            &"1".repeat(65),
        ] {
            assert!(schedule(invalid.into()).is_err(), "{invalid:?}");
        }
    }
}
