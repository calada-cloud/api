pub mod create_service;
pub mod get_service;
pub mod list_all_services;
pub mod list_services;
pub mod response;

use axum::Router;
use axum_extra::routing::{RouterExt, TypedPath};
use calada_common::CoreError;
use calada_core::domain::identifier::Identifier;
use calada_handlers::{ApiError, AppState};
use serde::Deserialize;

pub const TAG: &str = "services";

#[derive(TypedPath, Deserialize)]
#[typed_path("/projects/{project}/services", rejection(ApiError))]
pub struct ServicesPath {
    project: String,
}

pub fn router() -> Router<AppState> {
    Router::new()
        .typed_get(list_all_services::handler)
        .typed_get(list_services::handler)
        .typed_post(create_service::handler)
        .typed_get(get_service::handler)
}

/// A name that cannot exist is not found, like any other.
fn identifier(name: String) -> Result<Identifier, CoreError> {
    Identifier::try_from(name).map_err(|_| CoreError::NotFound)
}
