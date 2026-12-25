use axum::{Extension, Json, extract::State, http::StatusCode};
use calada_common::CoreError;
use calada_core::domain::{
    identifier::Identifier,
    person::Caller,
    service::{CreateDatabase, RestoreFrom},
};
use calada_handlers::{
    ApiError, ApiErrorResponse, AppState,
    body::{Body, Problems},
    to_the_end,
};
use serde::Deserialize;
use utoipa::ToSchema;

use crate::{
    ServicesPath, identifier,
    request::{ResourcesRequest, backup_settings, between, version},
    response::DatabaseDetailsResponse,
};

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
pub struct RestoreFromRequest {
    name: String,
    at: Option<String>,
}

impl RestoreFromRequest {
    fn read(self, problems: &mut Problems) -> Option<RestoreFrom> {
        let name = problems.check("/restoreFrom/name", Identifier::try_from(self.name));
        let at = self.at.map(|at| {
            let moment = at
                .parse()
                .map_err(|_| "Use a moment such as \"2026-12-24T03:30:00Z\".");
            problems.check("/restoreFrom/at", moment)
        });
        Some(RestoreFrom {
            name: name?,
            at: match at {
                Some(at) => Some(at?),
                None => None,
            },
        })
    }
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

impl TryFrom<CreateDatabaseRequest> for CreateDatabase {
    type Error = CoreError;

    fn try_from(request: CreateDatabaseRequest) -> Result<Self, Self::Error> {
        let mut problems = Problems::default();
        let restore_from = request
            .restore_from
            .map(|source| source.read(&mut problems));
        let backup = request.backup_settings;
        let name = problems.check("/name", Identifier::try_from(request.name));
        let version = problems.check("/version", version(request.version));
        let resources = request.resources.read(&mut problems);
        let copies = problems.check("/copies", between(1, 5, request.copies));
        let backup_settings = backup_settings(
            &mut problems,
            backup.enabled,
            backup.schedule,
            backup.retention_days,
        );
        let retain_days = problems.check("/retainDays", between(0, 90, request.retain_days));
        problems.into_result()?;

        let read = || {
            Some(Self {
                name: name?,
                version: version?,
                resources: resources?,
                copies: copies?,
                backup_settings: backup_settings?,
                retain_days: retain_days?,
                restore_from: match restore_from {
                    Some(source) => Some(source?),
                    None => None,
                },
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
        (status = 409, description = "The name is taken, or the quota or the maximum is exceeded, or there is no backup to restore", body = ApiErrorResponse),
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
    let creation = async move {
        let usecase = state.usecase;
        usecase.create_database(&caller, &project, command).await
    };
    let database = to_the_end(creation).await?;
    Ok((StatusCode::CREATED, Json(database.into())))
}
