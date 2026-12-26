use axum::{Extension, Json, extract::State};
use calada_common::CoreError;
use calada_core::domain::{identifier::DisplayName, person::Caller};
use calada_handlers::{ApiError, ApiErrorResponse, AppState, body::Body, to_the_end};
use serde::Deserialize;
use utoipa::ToSchema;

use crate::{OrganizationPath, get_organization::OrganizationDetailsResponse, identifier};

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct RenameOrganizationRequest {
    name: String,
}

#[utoipa::path(
    patch,
    path = "/api/v1/organizations/{organization}",
    operation_id = "renameOrganization",
    tag = crate::TAG,
    params(("organization" = String, Path)),
    security(("bearer" = [])),
    request_body = RenameOrganizationRequest,
    responses(
        (status = 200, description = "The organization, renamed", body = OrganizationDetailsResponse),
        (status = 400, description = "The name is malformed", body = ApiErrorResponse),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 403, description = "Only owners rename their organization", body = ApiErrorResponse),
        (status = 404, description = "The organization does not exist, or the caller is not in it", body = ApiErrorResponse),
        (status = 409, description = "Another organization has this name", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    OrganizationPath { organization }: OrganizationPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Body(request): Body<RenameOrganizationRequest>,
) -> Result<Json<OrganizationDetailsResponse>, ApiError> {
    let organization = identifier(organization).await?;
    let name = DisplayName::try_from(request.name)
        .map_err(|problem| CoreError::invalid("/name", problem.to_string()))?;
    let change = async move {
        let usecase = state.usecase;
        usecase
            .rename_organization(&caller, &organization, &name)
            .await
    };
    Ok(Json(to_the_end(change).await?.into()))
}
