use axum::{Extension, Json, extract::State};
use calada_core::domain::{person::Caller, resources::Resources};
use calada_handlers::{ApiError, ApiErrorResponse, AppState, body::Body, to_the_end};

use crate::{
    OrganizationQuotaPath, identifier, response::OrganizationQuotaResponse,
    set_quota::SetQuotaRequest,
};

#[utoipa::path(
    put,
    path = "/api/v1/organizations/{organization}/quota",
    operation_id = "setOrganizationQuota",
    tag = crate::TAG,
    params(("organization" = String, Path)),
    security(("bearer" = [])),
    request_body = SetQuotaRequest,
    responses(
        (status = 200, description = "The new quota", body = OrganizationQuotaResponse),
        (status = 400, description = "A field is missing, unknown or malformed", body = ApiErrorResponse),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 403, description = "Only the infra team changes the quota of an organization", body = ApiErrorResponse),
        (status = 404, description = "The organization does not exist, or the caller is not in it", body = ApiErrorResponse),
        (status = 409, description = "The projects received more, or the platform has not enough left", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    OrganizationQuotaPath { organization }: OrganizationQuotaPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Body(request): Body<SetQuotaRequest>,
) -> Result<Json<OrganizationQuotaResponse>, ApiError> {
    let organization = identifier(organization)?;
    let limit = Resources::try_from(request.limit)?;
    let change = async move {
        state
            .usecase
            .set_organization_quota(&caller, &organization, limit)
            .await
    };
    Ok(Json(to_the_end(change).await?.into()))
}
