use axum::{Extension, extract::State, http::StatusCode};
use calada_core::domain::{identifier::Identifier, person::Caller};
use calada_handlers::{ApiError, ApiErrorResponse, AppState, errors::not_found, to_the_end};

use crate::ProjectPath;

#[utoipa::path(
    delete,
    path = "/api/v1/projects/{project}",
    operation_id = "deleteProject",
    tag = crate::TAG,
    params(("project" = String, Path)),
    security(("bearer" = [])),
    responses(
        (status = 204, description = "The project does not exist any more"),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 403, description = "Only owners of the project delete it", body = ApiErrorResponse),
        (status = 404, description = "The project does not exist, or the caller cannot open it", body = ApiErrorResponse),
        (status = 409, description = "The project still has a service, or the data of a deleted one", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    ProjectPath { project }: ProjectPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<StatusCode, ApiError> {
    let Ok(project) = Identifier::try_from(project) else {
        return Err(not_found().await);
    };
    let change = async move { state.usecase.delete_project(&caller, &project).await };
    to_the_end(change).await?;
    Ok(StatusCode::NO_CONTENT)
}
