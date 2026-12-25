use axum::{Extension, Json, extract::State};
use axum_extra::routing::TypedPath;
use calada_common::CoreError;
use calada_core::domain::{identifier::Identifier, person::Caller};
use calada_handlers::{ApiError, ApiErrorResponse, AppState};
use serde::Deserialize;

use crate::{
    list_audit_entries::{ENTRIES, MOST_ENTRIES},
    parameters::Parameters,
    response::AuditPageResponse,
};

#[derive(TypedPath, Deserialize)]
#[typed_path("/projects/{project}/audit-log", rejection(ApiError))]
pub struct ProjectAuditLogPath {
    project: String,
}

#[utoipa::path(
    get,
    path = "/api/v1/projects/{project}/audit-log",
    operation_id = "listProjectAuditEntries",
    tag = crate::TAG,
    params(
        ("project" = String, Path),
        ("cursor" = Option<String>, Query, description = "The `nextCursor` of the previous page"),
        ("limit" = Option<u16>, Query, minimum = 1, maximum = 500),
    ),
    security(("bearer" = [])),
    responses(
        (status = 200, description = "The changes that were made, the most recent first", body = AuditPageResponse),
        (status = 400, description = "A parameter is unknown or malformed", body = ApiErrorResponse),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 404, description = "The project does not exist, or the caller is not in its team", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    ProjectAuditLogPath { project }: ProjectAuditLogPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    mut parameters: Parameters,
) -> Result<Json<AuditPageResponse>, ApiError> {
    let project = Identifier::try_from(project).map_err(|_| CoreError::NotFound)?;
    let cursor = parameters.one("cursor", |cursor| cursor.parse());
    let limit = parameters.number("limit", MOST_ENTRIES, ENTRIES);
    parameters.finish()?;
    let usecase = &state.usecase;
    let page = usecase
        .list_project_audit_entries(&caller, &project, cursor, limit)
        .await?;
    Ok(Json(page.into()))
}
