use axum::{Extension, Json, extract::State};
use axum_extra::routing::TypedPath;
use calada_common::CoreError;
use calada_core::domain::{identifier::Identifier, person::Caller};
use calada_handlers::{ApiError, ApiErrorResponse, AppState};
use serde::Deserialize;

use crate::{parameters::Parameters, response::AuditSummaryResponse, summarize_audit_log::count};

#[derive(TypedPath, Deserialize)]
#[typed_path("/organizations/{organization}/audit-log-summary", rejection(ApiError))]
pub struct OrganizationAuditSummaryPath {
    organization: String,
}

#[utoipa::path(
    get,
    path = "/api/v1/organizations/{organization}/audit-log-summary",
    operation_id = "summarizeOrganizationAuditLog",
    tag = crate::TAG,
    params(
        ("organization" = String, Path),
        ("from" = String, Query, format = DateTime, description = "Entries at or after this time"),
        ("to" = Option<String>, Query, format = DateTime, description = "Entries before this time. Without it, now"),
        ("parts" = Option<u16>, Query, minimum = 1, maximum = 200, description = "In how many equal parts the timeline cuts the period"),
        ("search" = Option<String>, Query, max_length = 200, description = "Words that must all be in the entry"),
        ("outcome" = Option<Vec<String>>, Query),
        ("error" = Option<Vec<String>>, Query),
        ("action" = Option<Vec<String>>, Query),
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
        (status = 403, description = "Only the owners of the organization read its log", body = ApiErrorResponse),
        (status = 404, description = "The organization does not exist, or the caller is not in it", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    OrganizationAuditSummaryPath { organization }: OrganizationAuditSummaryPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    parameters: Parameters,
) -> Result<Json<AuditSummaryResponse>, ApiError> {
    let organization = Identifier::try_from(organization).map_err(|_| CoreError::NotFound)?;
    let count = count(parameters)?;
    let usecase = &state.usecase;
    let summary = usecase
        .summarize_organization_audit_log(&caller, &organization, &count)
        .await?;
    Ok(Json(summary.into()))
}
