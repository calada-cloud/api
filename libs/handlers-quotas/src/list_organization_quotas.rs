use axum::{Extension, Json, extract::State};
use axum_extra::routing::TypedPath;
use calada_core::domain::person::Caller;
use calada_handlers::{ApiError, ApiErrorResponse, AppState, Items};
use serde::Deserialize;

use crate::response::OrganizationQuotaResponse;

#[derive(TypedPath, Deserialize)]
#[typed_path("/organization-quotas")]
pub struct OrganizationQuotasPath;

#[utoipa::path(
    get,
    path = "/api/v1/organization-quotas",
    operation_id = "listOrganizationQuotas",
    tag = crate::TAG,
    security(("bearer" = [])),
    responses(
        (status = 200, description = "The quota of every organization, sorted by organization name", body = Items<OrganizationQuotaResponse>),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 403, description = "Only the infra team sees every quota", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    _: OrganizationQuotasPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<Items<OrganizationQuotaResponse>>, ApiError> {
    let quotas = state.usecase.list_organization_quotas(&caller).await?;
    Ok(Json(quotas.into_iter().map(Into::into).collect()))
}
