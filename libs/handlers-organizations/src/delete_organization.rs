use axum::{Extension, extract::State, http::StatusCode};
use calada_core::domain::person::Caller;
use calada_handlers::{ApiError, ApiErrorResponse, AppState, to_the_end};

use crate::{OrganizationPath, identifier};

#[utoipa::path(
    delete,
    path = "/api/v1/organizations/{organization}",
    operation_id = "deleteOrganization",
    tag = crate::TAG,
    params(("organization" = String, Path)),
    security(("bearer" = [])),
    responses(
        (status = 204, description = "The organization does not exist any more"),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 403, description = "Only the infra team deletes organizations", body = ApiErrorResponse),
        (status = 404, description = "The organization does not exist, or the caller is not in it", body = ApiErrorResponse),
        (status = 409, description = "The organization still has a project", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    OrganizationPath { organization }: OrganizationPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<StatusCode, ApiError> {
    let organization = identifier(organization).await?;
    let change = async move {
        let usecase = state.usecase;
        usecase.delete_organization(&caller, &organization).await
    };
    to_the_end(change).await?;
    Ok(StatusCode::NO_CONTENT)
}
