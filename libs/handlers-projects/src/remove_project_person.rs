use axum::{Extension, extract::State, http::StatusCode};
use calada_core::domain::person::Caller;
use calada_handlers::{ApiError, ApiErrorResponse, AppState, to_the_end};

use crate::ProjectPersonPath;

#[utoipa::path(
    delete,
    path = "/api/v1/projects/{project}/people/{person}",
    operation_id = "removeProjectPerson",
    tag = crate::TAG,
    params(("project" = String, Path), ("person" = String, Path)),
    security(("bearer" = [])),
    responses(
        (status = 204, description = "The person has no role of their own on the project"),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 403, description = "Only owners of the project give roles on it", body = ApiErrorResponse),
        (status = 404, description = "The project does not exist, or the caller cannot open it", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    path: ProjectPersonPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<StatusCode, ApiError> {
    let (project, person) = path.target().await?;
    let change = async move {
        let usecase = state.usecase;
        usecase
            .set_project_person(&caller, &project, &person, None)
            .await
    };
    to_the_end(change).await?;
    Ok(StatusCode::NO_CONTENT)
}
