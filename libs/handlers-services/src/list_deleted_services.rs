use axum::{Extension, Json, extract::State};
use calada_core::domain::person::Caller;
use calada_handlers::{ApiError, ApiErrorResponse, AppState, Items};

use crate::{DeletedServicesPath, identifier, response::DeletedServiceResponse};

#[utoipa::path(
    get,
    path = "/api/v1/projects/{project}/deleted-services",
    operation_id = "listDeletedServices",
    tag = crate::DELETED_TAG,
    params(("project" = String, Path)),
    security(("bearer" = [])),
    responses(
        (status = 200, description = "The deleted services, the last deleted first", body = Items<DeletedServiceResponse>),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 404, description = "The project does not exist, or the caller is not in its team", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    DeletedServicesPath { project }: DeletedServicesPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<Items<DeletedServiceResponse>>, ApiError> {
    let project = identifier(project)?;
    let usecase = state.usecase;
    let services = usecase.list_deleted_services(&caller, &project).await?;
    Ok(Json(services.into_iter().map(Into::into).collect()))
}
