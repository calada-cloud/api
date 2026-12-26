use axum::{Extension, extract::State, http::StatusCode};
use calada_core::domain::person::Caller;
use calada_handlers::{ApiError, ApiErrorResponse, AppState, to_the_end};

use crate::OrganizationMemberPath;

#[utoipa::path(
    delete,
    path = "/api/v1/organizations/{organization}/members/{person}",
    operation_id = "removeOrganizationMember",
    tag = crate::TAG,
    params(("organization" = String, Path), ("person" = String, Path)),
    security(("bearer" = [])),
    responses(
        (status = 204, description = "The person is not in the organization nor in its teams, and has no access of their own on its services"),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 403, description = "Only owners remove members, and not themselves", body = ApiErrorResponse),
        (status = 404, description = "The organization or the person does not exist, or the caller is not in the organization", body = ApiErrorResponse),
        (status = 409, description = "The person is the only owner of a team", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    path: OrganizationMemberPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<StatusCode, ApiError> {
    let (organization, person) = path.target().await?;
    let change = async move {
        let usecase = state.usecase;
        usecase
            .remove_organization_member(&caller, &organization, &person)
            .await
    };
    to_the_end(change).await?;
    Ok(StatusCode::NO_CONTENT)
}
