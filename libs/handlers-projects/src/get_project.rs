use axum::{Extension, Json, extract::State};
use calada_core::domain::{identifier::Identifier, person::Caller};
use calada_handlers::{ApiError, ApiErrorResponse, AppState, errors::not_found};

use crate::{ProjectPath, response::ProjectDetailsResponse};

#[utoipa::path(
    get,
    path = "/api/v1/projects/{project}",
    operation_id = "getProject",
    tag = crate::TAG,
    params(("project" = String, Path)),
    security(("bearer" = [])),
    responses(
        (status = 200, description = "The project, and who has a role on it", body = ProjectDetailsResponse),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 404, description = "The project does not exist, or the caller cannot open it", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    ProjectPath { project }: ProjectPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<ProjectDetailsResponse>, ApiError> {
    let Ok(project) = Identifier::try_from(project) else {
        return Err(not_found().await);
    };
    let details = state.usecase.get_project(&caller, &project).await?;
    Ok(Json(details.into()))
}
