use axum::{Extension, Json, extract::State};
use axum_extra::routing::TypedPath;
use calada_common::CoreError;
use calada_core::domain::{audit::reading::AuditCount, person::Caller};
use calada_handlers::{ApiError, ApiErrorResponse, AppState};
use jiff::Timestamp;
use serde::Deserialize;

use crate::{parameters::Parameters, response::AuditSummaryResponse};

const MOST_PARTS: u16 = 200;
const PARTS: u16 = 48;

#[derive(TypedPath, Deserialize)]
#[typed_path("/audit-log-summary")]
pub struct AuditSummaryPath;

pub(crate) fn count(mut parameters: Parameters) -> Result<AuditCount, CoreError> {
    if !parameters.has("from") {
        parameters.missing("from");
    }
    let count = AuditCount {
        filter: parameters.filter(),
        from: parameters.moment("from").unwrap_or(Timestamp::UNIX_EPOCH),
        to: parameters.moment("to"),
        parts: parameters.number("parts", MOST_PARTS, PARTS),
    };
    parameters.finish()?;
    Ok(count)
}

#[utoipa::path(
    get,
    path = "/api/v1/audit-log-summary",
    operation_id = "summarizeAuditLog",
    tag = crate::TAG,
    params(
        ("from" = String, Query, format = DateTime, description = "Entries at or after this time"),
        ("to" = Option<String>, Query, format = DateTime, description = "Entries before this time. Without it, now"),
        ("parts" = Option<u16>, Query, minimum = 1, maximum = 200, description = "In how many equal parts the timeline cuts the period"),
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
        (status = 200, description = "The counts", body = AuditSummaryResponse),
        (status = 400, description = "A parameter is missing, unknown or malformed", body = ApiErrorResponse),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 403, description = "Only the infra team reads the whole log", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    _: AuditSummaryPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    parameters: Parameters,
) -> Result<Json<AuditSummaryResponse>, ApiError> {
    let count = count(parameters)?;
    let summary = state.usecase.summarize_audit_log(&caller, &count).await?;
    Ok(Json(summary.into()))
}
