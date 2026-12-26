use axum::{Extension, Json, extract::State, http::StatusCode};
use calada_common::CoreError;
use calada_core::domain::{identifier::DisplayName, person::Caller};
use calada_handlers::{ApiError, ApiErrorResponse, AppState, body::Body, to_the_end};
use serde::Deserialize;
use utoipa::ToSchema;

use crate::{OrganizationsPath, get_organization::OrganizationDetailsResponse};

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateOrganizationRequest {
    name: String,
}

#[utoipa::path(
    post,
    path = "/api/v1/organizations",
    operation_id = "createOrganization",
    tag = crate::TAG,
    security(("bearer" = [])),
    request_body = CreateOrganizationRequest,
    responses(
        (status = 201, description = "The organization, empty", body = OrganizationDetailsResponse),
        (status = 400, description = "A field is missing, unknown or malformed", body = ApiErrorResponse),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 403, description = "Only the infra team creates organizations", body = ApiErrorResponse),
        (status = 409, description = "Another organization has this name", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    _: OrganizationsPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Body(request): Body<CreateOrganizationRequest>,
) -> Result<(StatusCode, Json<OrganizationDetailsResponse>), ApiError> {
    let name = DisplayName::try_from(request.name)
        .map_err(|problem| CoreError::invalid("/name", problem.to_string()))?;
    let creation = async move { state.usecase.create_organization(&caller, &name).await };
    let organization = to_the_end(creation).await?;
    Ok((StatusCode::CREATED, Json(organization.into())))
}
