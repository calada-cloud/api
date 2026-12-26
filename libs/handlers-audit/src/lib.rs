pub mod get_audit_entry;
pub mod list_audit_entries;
pub mod list_organization_audit_entries;
pub mod list_project_audit_entries;
mod parameters;
pub mod response;
pub mod summarize_audit_log;
pub mod summarize_organization_audit_log;

use axum::Router;
use axum_extra::routing::RouterExt;
use calada_handlers::AppState;

pub const TAG: &str = "audit log";

pub fn router() -> Router<AppState> {
    Router::new()
        .typed_get(list_audit_entries::handler)
        .typed_get(get_audit_entry::handler)
        .typed_get(summarize_audit_log::handler)
        .typed_get(list_project_audit_entries::handler)
        .typed_get(list_organization_audit_entries::handler)
        .typed_get(summarize_organization_audit_log::handler)
}
