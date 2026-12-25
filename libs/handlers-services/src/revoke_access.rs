use axum::{Extension, extract::State, http::StatusCode};
use calada_core::domain::person::Caller;
use calada_handlers::{ApiError, ApiErrorResponse, AppState, to_the_end};

use crate::access::{AccessPath, AccessTarget};

#[utoipa::path(
    delete,
    path = "/api/v1/projects/{project}/services/{name}/access/{kind}/{id}",
    operation_id = "revokeAccess",
    tag = crate::ACCESS_TAG,
    params(("project" = String, Path), ("name" = String, Path), ("kind" = String, Path), ("id" = String, Path)),
    security(("bearer" = [])),
    responses(
        (status = 204, description = "The access is removed, or did not exist"),
        (status = 400, description = "The beneficiary is malformed", body = ApiErrorResponse),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 403, description = "Viewers do not remove accesses", body = ApiErrorResponse),
        (status = 404, description = "The service does not exist, or the caller is not in the team", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    path: AccessPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<StatusCode, ApiError> {
    let AccessTarget {
        project,
        name,
        beneficiary,
    } = path.try_into()?;
    let change = async move {
        let usecase = state.usecase;
        usecase
            .set_access(&caller, &project, &name, &beneficiary, None)
            .await
    };
    to_the_end(change).await?;
    Ok(StatusCode::NO_CONTENT)
}
