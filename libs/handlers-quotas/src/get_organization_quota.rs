use axum::{Extension, Json, extract::State};
use calada_core::domain::person::Caller;
use calada_handlers::{ApiError, ApiErrorResponse, AppState};

use crate::{OrganizationQuotaPath, identifier, response::OrganizationQuotaResponse};

#[utoipa::path(
    get,
    path = "/api/v1/organizations/{organization}/quota",
    operation_id = "getOrganizationQuota",
    tag = crate::TAG,
    params(("organization" = String, Path)),
    security(("bearer" = [])),
    responses(
        (status = 200, description = "What the organization can use, and what its projects received. Those who do not own it only get the projects they have a role on", body = OrganizationQuotaResponse),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 404, description = "The organization does not exist, or the caller is not in it", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    OrganizationQuotaPath { organization }: OrganizationQuotaPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<OrganizationQuotaResponse>, ApiError> {
    let organization = identifier(organization)?;
    let quota = state
        .usecase
        .get_organization_quota(&caller, &organization)
        .await?;
    Ok(Json(quota.into()))
}
