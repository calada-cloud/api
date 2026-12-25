use axum::{Extension, Json, extract::State};
use calada_core::domain::person::Caller;
use calada_handlers::{ApiError, ApiErrorResponse, AppState, Items};

use crate::{ProjectsPath, response::ProjectResponse};

#[utoipa::path(
    get,
    path = "/api/v1/projects",
    operation_id = "listProjects",
    tag = crate::TAG,
    security(("bearer" = [])),
    responses(
        (status = 200, description = "The projects of the caller, sorted by name", body = Items<ProjectResponse>),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    _: ProjectsPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<Items<ProjectResponse>>, ApiError> {
    let projects = state.usecase.list_projects(&caller).await?;
    Ok(Json(projects.into_iter().map(Into::into).collect()))
}
