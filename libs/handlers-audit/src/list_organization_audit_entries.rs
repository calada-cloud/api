use axum::{Extension, Json, extract::State};
use axum_extra::routing::TypedPath;
use calada_common::CoreError;
use calada_core::domain::{identifier::Identifier, person::Caller};
use calada_handlers::{ApiError, ApiErrorResponse, AppState};
use serde::Deserialize;

use crate::{list_audit_entries::search, parameters::Parameters, response::AuditPageResponse};

#[derive(TypedPath, Deserialize)]
#[typed_path("/organizations/{organization}/audit-log", rejection(ApiError))]
pub struct OrganizationAuditLogPath {
    organization: String,
}

#[utoipa::path(
    get,
    path = "/api/v1/organizations/{organization}/audit-log",
    operation_id = "listOrganizationAuditEntries",
    tag = crate::TAG,
    params(
        ("organization" = String, Path),
        ("cursor" = Option<String>, Query, description = "The `nextCursor` of the previous page, sent with the same filters"),
        ("limit" = Option<u16>, Query, minimum = 1, maximum = 500),
        ("from" = Option<String>, Query, format = DateTime, description = "Entries at or after this time"),
        ("to" = Option<String>, Query, format = DateTime, description = "Entries before this time"),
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
        (status = 200, description = "A page of entries, the most recent first", body = AuditPageResponse),
        (status = 400, description = "A parameter is missing, unknown or malformed", body = ApiErrorResponse),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 403, description = "Only the owners of the organization read its log", body = ApiErrorResponse),
        (status = 404, description = "The organization does not exist, or the caller is not in it", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    OrganizationAuditLogPath { organization }: OrganizationAuditLogPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    parameters: Parameters,
) -> Result<Json<AuditPageResponse>, ApiError> {
    let organization = Identifier::try_from(organization).map_err(|_| CoreError::NotFound)?;
    let search = search(parameters)?;
    let usecase = &state.usecase;
    let page = usecase
        .list_organization_audit_entries(&caller, &organization, &search)
        .await?;
    Ok(Json(page.into()))
}
