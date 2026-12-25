use axum::{Extension, Json, extract::State};
use calada_common::CoreError;
use calada_core::domain::{person::Caller, service::DatabasePatch};
use calada_handlers::{
    ApiError, ApiErrorResponse, AppState,
    body::{Body, Problems, not_null},
    to_the_end,
};
use serde::Deserialize;
use utoipa::ToSchema;

use crate::{
    ServicePath, identifier,
    request::{ResourcesRequest, backup_settings, between},
    response::DatabaseDetailsResponse,
};

/// Fields that are not sent do not change.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schema(as = UpdateService)]
pub struct UpdateServiceRequest {
    #[serde(default, deserialize_with = "not_null")]
    #[schema(nullable = false)]
    resources: Option<ResourcesRequest>,
    #[serde(default, deserialize_with = "not_null")]
    #[schema(nullable = false, minimum = 1, maximum = 5)]
    copies: Option<i64>,
    #[serde(default, deserialize_with = "not_null")]
    #[schema(nullable = false)]
    backup_settings: Option<WholeBackupSettingsRequest>,
    #[serde(default, deserialize_with = "not_null")]
    #[schema(nullable = false, minimum = 0, maximum = 90)]
    retain_days: Option<i64>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WholeBackupSettingsRequest {
    enabled: bool,
    schedule: String,
    #[schema(minimum = 1, maximum = 365)]
    retention_days: i64,
}

impl TryFrom<UpdateServiceRequest> for DatabasePatch {
    type Error = CoreError;

    fn try_from(request: UpdateServiceRequest) -> Result<Self, Self::Error> {
        let mut problems = Problems::default();
        let patch = Self {
            resources: request
                .resources
                .and_then(|resources| resources.read(&mut problems)),
            copies: request
                .copies
                .and_then(|copies| problems.check("/copies", between(1, 5, copies))),
            backup_settings: request.backup_settings.and_then(|backup| {
                let (enabled, days) = (backup.enabled, backup.retention_days);
                backup_settings(&mut problems, enabled, backup.schedule, days)
            }),
            retain_days: request
                .retain_days
                .and_then(|days| problems.check("/retainDays", between(0, 90, days))),
            access: None,
        };
        problems.into_result()?;
        if patch.is_empty() {
            return Err(CoreError::invalid("", "Send at least one field to change."));
        }
        Ok(patch)
    }
}

#[utoipa::path(
    patch,
    path = "/api/v1/projects/{project}/services/{name}",
    operation_id = "updateService",
    tag = crate::TAG,
    params(("project" = String, Path), ("name" = String, Path)),
    security(("bearer" = [])),
    request_body = UpdateServiceRequest,
    responses(
        (status = 200, description = "The service. `lastRequest` says later whether the change is applied", body = DatabaseDetailsResponse),
        (status = 400, description = "A field is unknown or malformed, or there is none", body = ApiErrorResponse),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 403, description = "Viewers do not change services", body = ApiErrorResponse),
        (status = 404, description = "It does not exist, or the caller is not in the team", body = ApiErrorResponse),
        (status = 409, description = "Storage would shrink, or the quota or the maximum is exceeded", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    ServicePath { project, name }: ServicePath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Body(request): Body<UpdateServiceRequest>,
) -> Result<Json<DatabaseDetailsResponse>, ApiError> {
    let (project, name) = (identifier(project)?, identifier(name)?);
    let patch = DatabasePatch::try_from(request)?;
    let change = async move {
        let usecase = state.usecase;
        usecase
            .update_database(&caller, &project, &name, &patch)
            .await
    };
    Ok(Json(to_the_end(change).await?.into()))
}
