mod access;
pub mod create_service;
pub mod delete_service;
pub mod get_service;
pub mod grant_access;
pub mod list_all_services;
pub mod list_deleted_services;
pub mod list_services;
pub mod recover_service;
mod request;
pub mod response;
pub mod revoke_access;
pub mod update_service;

use axum::Router;
use axum_extra::routing::{RouterExt, TypedPath};
use calada_common::CoreError;
use calada_core::domain::identifier::Identifier;
use calada_handlers::{ApiError, AppState};
use serde::Deserialize;

pub const TAG: &str = "services";
pub const ACCESS_TAG: &str = "access";
pub const DELETED_TAG: &str = "deleted services";

#[derive(TypedPath, Deserialize)]
#[typed_path("/projects/{project}/services", rejection(ApiError))]
pub struct ServicesPath {
    project: String,
}

#[derive(TypedPath, Deserialize)]
#[typed_path("/projects/{project}/services/{name}", rejection(ApiError))]
pub struct ServicePath {
    project: String,
    name: String,
}

#[derive(TypedPath, Deserialize)]
#[typed_path("/projects/{project}/deleted-services", rejection(ApiError))]
pub struct DeletedServicesPath {
    project: String,
}

#[derive(TypedPath, Deserialize)]
#[typed_path(
    "/projects/{project}/deleted-services/{name}/recover",
    rejection(ApiError)
)]
pub struct RecoverServicePath {
    project: String,
    name: String,
}

pub fn router() -> Router<AppState> {
    Router::new()
        .typed_get(list_all_services::handler)
        .typed_get(list_services::handler)
        .typed_post(create_service::handler)
        .typed_get(get_service::handler)
        .typed_patch(update_service::handler)
        .typed_delete(delete_service::handler)
        .typed_put(grant_access::handler)
        .typed_delete(revoke_access::handler)
        .typed_get(list_deleted_services::handler)
        .typed_post(recover_service::handler)
}

/// A name that cannot exist is not found, like any other.
fn identifier(name: String) -> Result<Identifier, CoreError> {
    Identifier::try_from(name).map_err(|_| CoreError::NotFound)
}
