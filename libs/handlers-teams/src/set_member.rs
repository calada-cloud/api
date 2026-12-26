use axum::{Extension, extract::State, http::StatusCode};
use calada_common::CoreError;
use calada_core::domain::{person::Caller, team::Role};
use calada_handlers::{ApiError, ApiErrorResponse, AppState, body::Body, to_the_end};
use serde::Deserialize;
use utoipa::ToSchema;

use crate::MemberPath;

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SetMemberRequest {
    role: String,
}

#[utoipa::path(
    put,
    path = "/api/v1/teams/{team}/members/{person}",
    operation_id = "setMember",
    tag = crate::TAG,
    params(("team" = String, Path), ("person" = String, Path)),
    security(("bearer" = [])),
    request_body = SetMemberRequest,
    responses(
        (status = 204, description = "The person has this role in the team"),
        (status = 400, description = "The role is malformed", body = ApiErrorResponse),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 403, description = "Only owners of the team or of its organization change members", body = ApiErrorResponse),
        (status = 404, description = "The team or the person does not exist, or the caller cannot see the team", body = ApiErrorResponse),
        (status = 409, description = "A team always has an owner", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    path: MemberPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Body(request): Body<SetMemberRequest>,
) -> Result<StatusCode, ApiError> {
    let (team, person) = path.target().await?;
    let role = Role::try_from(request.role)
        .map_err(|problem| CoreError::invalid("/role", problem.to_string()))?;
    let change = async move {
        let usecase = state.usecase;
        usecase
            .set_member(&caller, &team, &person, Some(role))
            .await
    };
    to_the_end(change).await?;
    Ok(StatusCode::NO_CONTENT)
}
