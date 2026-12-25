use axum::{Extension, Json, extract::State};
use axum_extra::routing::TypedPath;
use calada_core::domain::person::Caller;
use calada_handlers::{ApiError, ApiErrorResponse, AppState};
use serde::Deserialize;

use crate::{identifier, response::DatabaseDetailsResponse};

#[derive(TypedPath, Deserialize)]
#[typed_path("/projects/{project}/services/{name}", rejection(ApiError))]
pub struct ServicePath {
    project: String,
    name: String,
}

#[utoipa::path(
    get,
    path = "/api/v1/projects/{project}/services/{name}",
    operation_id = "getService",
    tag = crate::TAG,
    params(("project" = String, Path), ("name" = String, Path)),
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Everything about the service", body = DatabaseDetailsResponse),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 404, description = "It does not exist, or the caller is not in the team", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    ServicePath { project, name }: ServicePath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<DatabaseDetailsResponse>, ApiError> {
    let (project, name) = (identifier(project)?, identifier(name)?);
    let service = state.usecase.get_service(&caller, &project, &name).await?;
    Ok(Json(service.into()))
}
