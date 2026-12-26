pub mod get_organization_quota;
pub mod get_quota;
pub mod list_organization_quotas;
pub mod list_quotas;
pub mod list_rules;
pub mod response;
pub mod set_organization_quota;
pub mod set_quota;
pub mod set_rule;

use axum::Router;
use axum_extra::routing::{RouterExt, TypedPath};
use calada_common::CoreError;
use calada_core::domain::identifier::Identifier;
use calada_handlers::{ApiError, AppState};
use serde::Deserialize;

pub const TAG: &str = "quotas";
pub const RULES_TAG: &str = "rules";

#[derive(TypedPath, Deserialize)]
#[typed_path("/projects/{project}/quota", rejection(ApiError))]
pub struct QuotaPath {
    project: String,
}

#[derive(TypedPath, Deserialize)]
#[typed_path("/organizations/{organization}/quota", rejection(ApiError))]
pub struct OrganizationQuotaPath {
    organization: String,
}

pub fn router() -> Router<AppState> {
    Router::new()
        .typed_get(list_organization_quotas::handler)
        .typed_get(get_organization_quota::handler)
        .typed_put(set_organization_quota::handler)
        .typed_get(list_quotas::handler)
        .typed_get(get_quota::handler)
        .typed_put(set_quota::handler)
        .typed_get(list_rules::handler)
        .typed_put(set_rule::handler)
}

/// A project or an organization whose identifier cannot exist is not found, like any other.
fn identifier(id: String) -> Result<Identifier, CoreError> {
    Identifier::try_from(id).map_err(|_| CoreError::NotFound)
}
