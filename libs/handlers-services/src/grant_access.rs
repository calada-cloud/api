use axum::{Extension, extract::State, http::StatusCode};
use calada_common::CoreError;
use calada_core::domain::{person::Caller, service::access::AccessRole};
use calada_handlers::{ApiError, ApiErrorResponse, AppState, body::Body, to_the_end};
use serde::Deserialize;
use utoipa::ToSchema;

use crate::access::{AccessPath, AccessTarget};

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct GrantAccessRequest {
    /// `read`, `write` or `admin`
    role: String,
}

#[utoipa::path(
    put,
    path = "/api/v1/projects/{project}/services/{name}/access/{kind}/{id}",
    operation_id = "grantAccess",
    tag = crate::ACCESS_TAG,
    params(("project" = String, Path), ("name" = String, Path), ("kind" = String, Path), ("id" = String, Path)),
    security(("bearer" = [])),
    request_body = GrantAccessRequest,
    responses(
        (status = 204, description = "The access is recorded. It works once `access.state` is `confirmed`"),
        (status = 400, description = "The role or the beneficiary is malformed, or the service has 100 accesses", body = ApiErrorResponse),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 403, description = "Viewers do not give accesses", body = ApiErrorResponse),
        (status = 404, description = "The service does not exist, or the caller is not in the team", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    path: AccessPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Body(request): Body<GrantAccessRequest>,
) -> Result<StatusCode, ApiError> {
    let AccessTarget {
        project,
        name,
        beneficiary,
    } = path.try_into()?;
    let role = AccessRole::try_from(request.role.as_str())
        .map_err(|problem| CoreError::invalid("/role", problem.to_string()))?;
    let change = async move {
        let usecase = state.usecase;
        usecase
            .set_access(&caller, &project, &name, &beneficiary, Some(role))
            .await
    };
    to_the_end(change).await?;
    Ok(StatusCode::NO_CONTENT)
}
