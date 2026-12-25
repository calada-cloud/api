pub mod get_session;

use axum::Router;
use axum_extra::routing::RouterExt;
use calada_handlers::AppState;

pub const TAG: &str = "session";

pub fn router() -> Router<AppState> {
    Router::new().typed_get(get_session::handler)
}
