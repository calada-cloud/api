use calada_handlers::{ApiErrorResponse, health};
use calada_handlers_audit::{
    self as audit, get_audit_entry, list_audit_entries, list_organization_audit_entries,
    list_project_audit_entries, summarize_audit_log, summarize_organization_audit_log,
};
use calada_handlers_catalog::{self as catalog, list_catalog};
use calada_handlers_identity::{self as identity, get_session};
use calada_handlers_organizations::{
    self as organizations, create_organization, delete_organization, get_organization,
    list_organization_teams, list_organizations, remove_organization_member, rename_organization,
    set_organization_member,
};
use calada_handlers_platform::{self as platform, get_platform};
use calada_handlers_projects::{
    self as projects, create_project, delete_project, get_project, list_projects,
    remove_project_person, remove_project_team, set_project_person, set_project_team,
};
use calada_handlers_quotas::{
    self as quotas, get_organization_quota, get_quota, list_organization_quotas, list_quotas,
    list_rules, set_organization_quota, set_quota, set_rule,
};
use calada_handlers_services::{
    self as services, create_service, delete_service, get_service, grant_access, list_all_services,
    list_deleted_services, list_services, recover_service, revoke_access, update_service,
};
use calada_handlers_teams::{
    self as teams, add_member, create_team, delete_team, get_team, remove_member,
};
use utoipa::{
    Modify, OpenApi,
    openapi::security::{HttpAuthScheme, HttpBuilder, SecurityScheme},
};

#[derive(OpenApi)]
#[openapi(
    info(title = "Calada API"),
    paths(
        health::live,
        health::ready,
        get_session::handler,
        list_catalog::handler,
        list_organizations::handler,
        create_organization::handler,
        rename_organization::handler,
        delete_organization::handler,
        get_organization::handler,
        list_organization_teams::handler,
        create_team::handler,
        delete_team::handler,
        get_team::handler,
        add_member::handler,
        remove_member::handler,
        set_organization_member::handler,
        remove_organization_member::handler,
        list_projects::handler,
        create_project::handler,
        get_project::handler,
        delete_project::handler,
        set_project_team::handler,
        remove_project_team::handler,
        set_project_person::handler,
        remove_project_person::handler,
        list_all_services::handler,
        list_services::handler,
        create_service::handler,
        get_service::handler,
        update_service::handler,
        delete_service::handler,
        grant_access::handler,
        revoke_access::handler,
        list_deleted_services::handler,
        recover_service::handler,
        list_organization_quotas::handler,
        get_organization_quota::handler,
        set_organization_quota::handler,
        list_quotas::handler,
        get_quota::handler,
        set_quota::handler,
        list_rules::handler,
        set_rule::handler,
        get_platform::handler,
        list_audit_entries::handler,
        get_audit_entry::handler,
        summarize_audit_log::handler,
        list_project_audit_entries::handler,
        list_organization_audit_entries::handler,
        summarize_organization_audit_log::handler,
    ),
    components(schemas(ApiErrorResponse)),
    modifiers(&Security),
    tags(
        (name = health::TAG, description = "Whether the API can serve requests"),
        (name = identity::TAG, description = "The person who is signed in"),
        (name = catalog::TAG, description = "What can be created"),
        (name = organizations::TAG, description = "Projects, teams and members, with a quota"),
        (name = teams::TAG, description = "People who get the same role on a project together"),
        (name = projects::TAG, description = "A project belongs to one organization and contains services"),
        (name = services::TAG, description = "What runs in a project"),
        (name = services::ACCESS_TAG, description = "Who can use a service"),
        (name = services::DELETED_TAG, description = "What was deleted and still has its data"),
        (name = quotas::TAG, description = "What the services of a project can use in all"),
        (name = quotas::RULES_TAG, description = "What can be created alone in a project"),
        (name = platform::TAG, description = "The machines, and the memory the services reserve"),
        (name = audit::TAG, description = "Who changed what, and what was refused"),
    )
)]
pub struct ApiDoc;

struct Security;

impl Modify for Security {
    fn modify(&self, document: &mut utoipa::openapi::OpenApi) {
        let bearer = HttpBuilder::new()
            .scheme(HttpAuthScheme::Bearer)
            .bearer_format("JWT")
            .build();
        document
            .components
            .get_or_insert_default()
            .add_security_scheme("bearer", SecurityScheme::Http(bearer));
    }
}
