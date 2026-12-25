use axum::{Extension, Json, extract::State};
use axum_extra::routing::TypedPath;
use calada_core::domain::person::Caller;
use calada_handlers::{ApiError, ApiErrorResponse, AppState};
use jiff::Timestamp;
use serde::Deserialize;

use crate::response::PlatformResponse;

#[derive(TypedPath, Deserialize)]
#[typed_path("/platform")]
pub struct PlatformPath;

#[utoipa::path(
    get,
    path = "/api/v1/platform",
    operation_id = "getPlatform",
    tag = crate::TAG,
    security(("bearer" = [])),
    responses(
        (status = 200, description = "The machines and the memory history", body = PlatformResponse),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 403, description = "Only the infra team sees the platform", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    _: PlatformPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<PlatformResponse>, ApiError> {
    let platform = state
        .usecase
        .get_platform(&caller, Timestamp::now())
        .await?;
    Ok(Json(platform.into()))
}
