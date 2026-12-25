use axum::{Extension, Json, extract::State};
use axum_extra::routing::TypedPath;
use calada_common::CoreError;
use calada_core::domain::person::Caller;
use calada_handlers::{ApiError, ApiErrorResponse, AppState};
use serde::Deserialize;
use uuid::Uuid;

use crate::response::AuditEntryResponse;

#[derive(TypedPath, Deserialize)]
#[typed_path("/audit-log/{entry}", rejection(ApiError))]
pub struct AuditEntryPath {
    entry: String,
}

#[utoipa::path(
    get,
    path = "/api/v1/audit-log/{entry}",
    operation_id = "getAuditEntry",
    tag = crate::TAG,
    params(("entry" = String, Path)),
    security(("bearer" = [])),
    responses(
        (status = 200, description = "The entry", body = AuditEntryResponse),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 403, description = "Only the infra team reads the whole log", body = ApiErrorResponse),
        (status = 404, description = "The entry does not exist", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    AuditEntryPath { entry }: AuditEntryPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<AuditEntryResponse>, ApiError> {
    if !caller.infra {
        return Err(CoreError::Forbidden.into());
    }
    let entry = Uuid::try_parse(&entry).map_err(|_| CoreError::NotFound)?;
    let entry = state.usecase.get_audit_entry(&caller, entry).await?;
    Ok(Json(entry.into()))
}
