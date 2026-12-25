use axum::{Extension, Json, extract::State};
use calada_core::domain::person::Caller;
use calada_handlers::{ApiError, ApiErrorResponse, AppState, Items};

use crate::{ServicesPath, identifier, response::DatabaseResponse};

#[utoipa::path(
    get,
    path = "/api/v1/projects/{project}/services",
    operation_id = "listServices",
    tag = crate::TAG,
    params(("project" = String, Path)),
    security(("bearer" = [])),
    responses(
        (status = 200, description = "The services of the project, sorted by name", body = Items<DatabaseResponse>),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 404, description = "The project does not exist, or the caller is not in its team", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    ServicesPath { project }: ServicesPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<Items<DatabaseResponse>>, ApiError> {
    let project = identifier(project)?;
    let services = state.usecase.list_services(&caller, &project).await?;
    Ok(Json(services.into_iter().map(Into::into).collect()))
}
