use axum::{Extension, Json, extract::State, http::StatusCode};
use calada_core::domain::person::Caller;
use calada_handlers::{ApiError, ApiErrorResponse, AppState, to_the_end};

use crate::{RecoverServicePath, identifier, response::DatabaseDetailsResponse};

#[utoipa::path(
    post,
    path = "/api/v1/projects/{project}/deleted-services/{name}/recover",
    operation_id = "recoverService",
    tag = crate::DELETED_TAG,
    params(("project" = String, Path), ("name" = String, Path)),
    security(("bearer" = [])),
    responses(
        (status = 201, description = "The service, which starts", body = DatabaseDetailsResponse),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 403, description = "Viewers do not recover services", body = ApiErrorResponse),
        (status = 404, description = "No deleted service has this name, or the caller is not in the team", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    RecoverServicePath { project, name }: RecoverServicePath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<(StatusCode, Json<DatabaseDetailsResponse>), ApiError> {
    let (project, name) = (identifier(project)?, identifier(name)?);
    let recovery = async move {
        let usecase = state.usecase;
        usecase.recover_database(&caller, &project, &name).await
    };
    let database = to_the_end(recovery).await?;
    Ok((StatusCode::CREATED, Json(database.into())))
}
