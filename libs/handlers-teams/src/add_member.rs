use axum::{Extension, extract::State, http::StatusCode};
use calada_core::domain::{person::Caller, team::service::Membership};
use calada_handlers::{ApiError, ApiErrorResponse, AppState, to_the_end};

use crate::MemberPath;

#[utoipa::path(
    put,
    path = "/api/v1/teams/{team}/members/{person}",
    operation_id = "addMember",
    tag = crate::TAG,
    params(("team" = String, Path), ("person" = String, Path)),
    security(("bearer" = [])),
    responses(
        (status = 204, description = "The person is in the team"),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 403, description = "Only owners of the organization change members", body = ApiErrorResponse),
        (status = 404, description = "The team does not exist, the caller cannot see it, or the person is not in its organization", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    path: MemberPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<StatusCode, ApiError> {
    let (team, person) = path.target().await?;
    let change = async move {
        let usecase = state.usecase;
        usecase
            .set_member(&caller, &team, &person, Membership::In)
            .await
    };
    to_the_end(change).await?;
    Ok(StatusCode::NO_CONTENT)
}
