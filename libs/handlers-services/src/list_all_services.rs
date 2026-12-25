use axum::{Extension, Json, extract::State};
use axum_extra::routing::TypedPath;
use calada_core::domain::person::Caller;
use calada_handlers::{ApiError, ApiErrorResponse, AppState, Items};
use serde::Deserialize;

use crate::response::DatabaseResponse;

#[derive(TypedPath, Deserialize)]
#[typed_path("/services")]
pub struct AllServicesPath;

#[utoipa::path(
    get,
    path = "/api/v1/services",
    operation_id = "listAllServices",
    tag = crate::TAG,
    security(("bearer" = [])),
    responses(
        (status = 200, description = "The services of every project, sorted by project then by name", body = Items<DatabaseResponse>),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 403, description = "Only the infra team sees every service", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    _: AllServicesPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<Items<DatabaseResponse>>, ApiError> {
    let services = state.usecase.list_all_services(&caller).await?;
    Ok(Json(services.into_iter().map(Into::into).collect()))
}
