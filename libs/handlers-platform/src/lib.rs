pub mod get_platform;
pub mod response;

use axum::Router;
use axum_extra::routing::RouterExt;
use calada_handlers::AppState;

pub const TAG: &str = "platform";

pub fn router() -> Router<AppState> {
    Router::new().typed_get(get_platform::handler)
}
