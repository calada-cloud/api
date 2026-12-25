use axum::{Extension, extract::State, http::StatusCode};
use calada_core::domain::person::Caller;
use calada_handlers::{ApiError, ApiErrorResponse, AppState, to_the_end};

use crate::{ServicePath, identifier};

#[utoipa::path(
    delete,
    path = "/api/v1/projects/{project}/services/{name}",
    operation_id = "deleteService",
    tag = crate::TAG,
    params(("project" = String, Path), ("name" = String, Path)),
    security(("bearer" = [])),
    responses(
        (status = 204, description = "The service is deleted. Its data stays during `retainDays`"),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 403, description = "Viewers do not delete services", body = ApiErrorResponse),
        (status = 404, description = "It does not exist, or the caller is not in the team", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    ServicePath { project, name }: ServicePath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<StatusCode, ApiError> {
    let (project, name) = (identifier(project)?, identifier(name)?);
    let deletion = async move {
        let usecase = state.usecase;
        usecase.delete_database(&caller, &project, &name).await
    };
    to_the_end(deletion).await?;
    Ok(StatusCode::NO_CONTENT)
}
