use axum::{Extension, Json, extract::State};
use calada_core::domain::person::Caller;
use calada_handlers::{ApiError, ApiErrorResponse, AppState};

use crate::{QuotaPath, identifier, response::QuotaResponse};

#[utoipa::path(
    get,
    path = "/api/v1/teams/{team}/quota",
    operation_id = "getQuota",
    tag = crate::TAG,
    params(("team" = String, Path)),
    security(("bearer" = [])),
    responses(
        (status = 200, description = "What the team can use, what it uses, and where", body = QuotaResponse),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 404, description = "The team does not exist, or the caller neither is in it nor owns its organization", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    QuotaPath { team }: QuotaPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<QuotaResponse>, ApiError> {
    let quota = state.usecase.get_quota(&caller, &identifier(team)?).await?;
    Ok(Json(quota.into()))
}
