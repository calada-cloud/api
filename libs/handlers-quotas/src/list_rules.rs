use axum::{Extension, Json, extract::State};
use axum_extra::routing::TypedPath;
use calada_core::domain::person::Caller;
use calada_handlers::{ApiError, ApiErrorResponse, AppState, Items};
use serde::Deserialize;

use crate::{identifier, response::RuleResponse};

#[derive(TypedPath, Deserialize)]
#[typed_path("/teams/{team}/rules", rejection(ApiError))]
pub struct RulesPath {
    team: String,
}

#[utoipa::path(
    get,
    path = "/api/v1/teams/{team}/rules",
    operation_id = "listRules",
    tag = crate::RULES_TAG,
    params(("team" = String, Path)),
    security(("bearer" = [])),
    responses(
        (status = 200, description = "One rule for each kind of service", body = Items<RuleResponse>),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 404, description = "The team does not exist, or the caller neither is in it nor owns its organization", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    RulesPath { team }: RulesPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<Items<RuleResponse>>, ApiError> {
    let rule = state.usecase.get_rule(&caller, &identifier(team)?).await?;
    Ok(Json([rule].into_iter().map(Into::into).collect()))
}
