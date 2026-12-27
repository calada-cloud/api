use axum::{Extension, Json, extract::State};
use axum_extra::routing::TypedPath;
use calada_common::CoreError;
use calada_core::domain::{audit::reading::AuditSearch, person::Caller};
use calada_handlers::{ApiError, ApiErrorResponse, AppState};
use serde::Deserialize;

use crate::{parameters::Parameters, response::AuditPageResponse};

pub const MOST_ENTRIES: u16 = 500;
pub const ENTRIES: u16 = 50;

#[derive(TypedPath, Deserialize)]
#[typed_path("/audit-log")]
pub struct AuditLogPath;

pub(crate) fn search(mut parameters: Parameters) -> Result<AuditSearch, CoreError> {
    let search = AuditSearch {
        filter: parameters.filter(),
        from: parameters.moment("from"),
        to: parameters.moment("to"),
        cursor: parameters.one("cursor", |cursor| cursor.parse()),
        limit: parameters.number("limit", MOST_ENTRIES, ENTRIES),
    };
    parameters.finish()?;
    Ok(search)
}

#[utoipa::path(
    get,
    path = "/api/v1/audit-log",
    operation_id = "listAuditEntries",
    tag = crate::TAG,
    params(
        ("cursor" = Option<String>, Query, description = "The `nextCursor` of the previous page, sent with the same filters"),
        ("limit" = Option<u16>, Query, minimum = 1, maximum = 500),
        ("from" = Option<String>, Query, format = DateTime, description = "Entries at or after this time"),
        ("to" = Option<String>, Query, format = DateTime, description = "Entries before this time"),
        ("search" = Option<String>, Query, max_length = 200, description = "Words that must all be in the entry"),
        ("outcome" = Option<Vec<String>>, Query),
        ("error" = Option<Vec<String>>, Query),
        ("action" = Option<Vec<String>>, Query),
        ("organization" = Option<Vec<String>>, Query, description = "Identifiers or names"),
        ("project" = Option<Vec<String>>, Query, description = "Identifiers or names"),
        ("team" = Option<Vec<String>>, Query, description = "Identifiers or names"),
        ("actor" = Option<Vec<String>>, Query, description = "Identities or names"),
        ("resource" = Option<Vec<String>>, Query, description = "The service, or else the project, the team or the organization"),
    ),
    security(("bearer" = [])),
    responses(
        (status = 200, description = "A page of entries, the most recent first", body = AuditPageResponse),
        (status = 400, description = "A parameter is unknown or malformed", body = ApiErrorResponse),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 403, description = "Only the infra team reads the whole log", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    _: AuditLogPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    parameters: Parameters,
) -> Result<Json<AuditPageResponse>, ApiError> {
    let search = search(parameters)?;
    let page = state.usecase.list_audit_entries(&caller, &search).await?;
    Ok(Json(page.into()))
}
