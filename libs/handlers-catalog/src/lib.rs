pub mod list_catalog;

use axum::Router;
use axum_extra::routing::RouterExt;
use calada_handlers::AppState;

pub const TAG: &str = "catalog";

pub fn router() -> Router<AppState> {
    Router::new().typed_get(list_catalog::handler)
}
