use axum::{Extension, extract::State, http::StatusCode};
use calada_core::domain::person::Caller;
use calada_handlers::{ApiError, ApiErrorResponse, AppState, to_the_end};

use crate::MemberPath;

#[utoipa::path(
    delete,
    path = "/api/v1/teams/{team}/members/{person}",
    operation_id = "removeMember",
    tag = crate::TAG,
    params(("team" = String, Path), ("person" = String, Path)),
    security(("bearer" = [])),
    responses(
        (status = 204, description = "The person is not in the team"),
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
) -> Result<StatusCode, ApiError> {
    let (team, person) = path.target().await?;
    let change = async move {
        let usecase = state.usecase;
        usecase.set_member(&caller, &team, &person, None).await
    };
    to_the_end(change).await?;
    Ok(StatusCode::NO_CONTENT)
}
