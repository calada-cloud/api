use axum::{Extension, Json, extract::State};
use axum_extra::routing::TypedPath;
use calada_core::domain::person::Caller;
use calada_handlers::{ApiError, ApiErrorResponse, AppState, Items};
use serde::Deserialize;

use crate::response::QuotaResponse;

#[derive(TypedPath, Deserialize)]
#[typed_path("/quotas")]
pub struct QuotasPath;

#[utoipa::path(
    get,
    path = "/api/v1/quotas",
    operation_id = "listQuotas",
    tag = crate::TAG,
    security(("bearer" = [])),
    responses(
        (status = 200, description = "The quota of every project, sorted by project name", body = Items<QuotaResponse>),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 403, description = "Only the infra team sees every quota", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    _: QuotasPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<Items<QuotaResponse>>, ApiError> {
    let quotas = state.usecase.list_quotas(&caller).await?;
    Ok(Json(quotas.into_iter().map(Into::into).collect()))
}
