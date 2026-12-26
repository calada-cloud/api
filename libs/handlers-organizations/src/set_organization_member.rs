use axum::{Extension, extract::State, http::StatusCode};
use calada_common::CoreError;
use calada_core::domain::{organization::OrganizationRole, person::Caller};
use calada_handlers::{ApiError, ApiErrorResponse, AppState, body::Body, to_the_end};
use serde::Deserialize;
use utoipa::ToSchema;

use crate::OrganizationMemberPath;

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SetOrganizationMemberRequest {
    role: String,
}

#[utoipa::path(
    put,
    path = "/api/v1/organizations/{organization}/members/{person}",
    operation_id = "setOrganizationMember",
    tag = crate::TAG,
    params(("organization" = String, Path), ("person" = String, Path)),
    security(("bearer" = [])),
    request_body = SetOrganizationMemberRequest,
    responses(
        (status = 204, description = "The person has this role in the organization"),
        (status = 400, description = "The role is malformed", body = ApiErrorResponse),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 403, description = "Only owners change the members, and not themselves", body = ApiErrorResponse),
        (status = 404, description = "The organization or the person does not exist, or the caller is not in the organization", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    path: OrganizationMemberPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Body(request): Body<SetOrganizationMemberRequest>,
) -> Result<StatusCode, ApiError> {
    let (organization, person) = path.target().await?;
    let role = OrganizationRole::try_from(request.role)
        .map_err(|problem| CoreError::invalid("/role", problem.to_string()))?;
    let change = async move {
        let usecase = state.usecase;
        usecase
            .set_organization_member(&caller, &organization, &person, role)
            .await
    };
    to_the_end(change).await?;
    Ok(StatusCode::NO_CONTENT)
}
