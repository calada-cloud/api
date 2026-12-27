#![allow(clippy::unwrap_used)]

mod support;

use calada_core::{
    ImportUseCase,
    domain::directory::{Directory, file::DirectoryFile},
};
use serde_json::{Value, json};
use support::{Platform, import, teams, with_platform};

async fn organization_limit(platform: &Platform, organization: &str) -> (i64, i64, i64) {
    let sql = "SELECT cpu_millicores, memory_mib, storage_mib FROM quotas.organization_limits
               WHERE organization_id = $1";
    let query = sqlx::query_as(sql).bind(organization);
    query.fetch_one(&platform.pool).await.unwrap()
}

fn boutique(cpu: &str) -> Value {
    json!({
        "id": "boutique",
        "quota": {"cpu": cpu, "memory": "32Gi", "storage": "500Gi"},
        "maximum": {"database": {"memory": "8Gi"}},
    })
}

fn directory(organizations: Value) -> Directory {
    let file = json!({ "organizations": organizations });
    let file: DirectoryFile = serde_json::from_value(file).unwrap();
    Directory::try_from(file).unwrap()
}

fn without_an_organization_quota() -> Value {
    let mut organizations = teams();
    organizations[0].as_object_mut().unwrap().remove("quota");
    organizations
}

#[tokio::test]
async fn an_import_adds_and_updates_but_never_removes() {
    with_platform(async |platform| {
        platform.open_projects().await;

        let mut teams = teams();
        let web = &mut teams[0]["teams"][0];
        web["name"] = json!("Web");
        web["members"] = json!([
            {"id": "lea", "name": "Léa Martin"},
            {"id": "tom", "name": "Tom Nguyen"},
        ]);
        let mut project = boutique("20");
        project.as_object_mut().unwrap().remove("maximum");
        project["teams"] = json!([{"id": "produit-web", "role": "viewer"}]);
        project["people"] = json!([{"id": "lea", "role": "owner"}]);
        teams[0]["projects"] = json!([project]);
        teams[0]["teams"].as_array_mut().unwrap().pop();
        import(&platform.pool, teams).await;

        for (who, role) in [
            ("lea", "owner"),
            ("karim", "owner"),
            ("paul", "viewer"),
            ("tom", "viewer"),
        ] {
            let (_, seen) = platform.get(who, "/projects").await;
            assert_eq!(seen["items"][0]["role"], role, "{who}");
        }
        let (_, web) = platform.get("marc", "/teams/produit-web").await;
        assert_eq!(web["name"], "Web");
        assert_eq!(web["members"].as_array().unwrap().len(), 4);
        for (sql, expected) in [
            (
                "SELECT cpu_millicores::text FROM quotas.limits WHERE project_id = 'boutique'",
                "20000",
            ),
            (
                "SELECT cpu_millicores::text FROM quotas.limits WHERE project_id = 'statistiques'",
                "8000",
            ),
            (
                "SELECT person_id FROM directory.members WHERE team_id = 'donnees'",
                "samira",
            ),
            ("SELECT maximum_amount::text FROM quotas.rules", "16384"),
            (
                "SELECT role FROM directory.organization_members WHERE person_id = 'paul'",
                "member",
            ),
        ] {
            assert_eq!(platform.text(sql).await, expected);
        }
    })
    .await;
}

#[tokio::test]
async fn the_same_file_twice_changes_nothing() {
    with_platform(async |platform| {
        platform.open_projects().await;
        let mut organizations = teams();
        let mut project = boutique("16");
        project["teams"] = json!([{"id": "donnees", "role": "developer"}]);
        project["people"] = json!([{"id": "lea", "role": "owner"}, {"id": "samira", "role": "viewer"}]);
        organizations[0]["projects"] = json!([project]);
        import(&platform.pool, organizations.clone()).await;
        let rows = "SELECT jsonb_build_object(
            'people', (SELECT jsonb_agg(p ORDER BY id) FROM directory.people p),
            'teams', (SELECT jsonb_agg(t ORDER BY id) FROM directory.teams t),
            'organization_members', (SELECT jsonb_agg(o ORDER BY person_id) FROM directory.organization_members o),
            'members', (SELECT jsonb_agg(m ORDER BY person_id) FROM directory.members m),
            'project_people', (SELECT jsonb_agg(p ORDER BY project_id, person_id) FROM directory.project_people p),
            'project_teams', (SELECT jsonb_agg(p ORDER BY project_id, team_id) FROM directory.project_teams p),
            'limits', (SELECT jsonb_agg(l ORDER BY project_id) FROM quotas.limits l),
            'organization_limits', (SELECT jsonb_agg(q ORDER BY organization_id) FROM quotas.organization_limits q),
            'rules', (SELECT jsonb_agg(r ORDER BY project_id) FROM quotas.rules r))::text";
        let before = platform.text(rows).await;
        import(&platform.pool, organizations).await;
        assert_eq!(platform.text(rows).await, before);
    })
    .await;
}

#[tokio::test]
async fn an_organization_has_the_quota_of_the_file() {
    with_platform(async |platform| {
        assert_eq!(
            organization_limit(&platform, "exemple").await,
            (32000, 131072, 2097152)
        );
    })
    .await;
}

#[tokio::test]
async fn without_a_quota_an_organization_has_what_its_projects_received() {
    with_platform(async |platform| {
        import(
            &platform.pool,
            json!([{"id": "autre", "name": "Autre", "teams": []}]),
        )
        .await;
        assert_eq!(organization_limit(&platform, "autre").await, (0, 0, 0));

        platform.open_projects().await;
        let mut higher = without_an_organization_quota();
        higher[0]["projects"] = json!([boutique("40")]);
        import(&platform.pool, higher).await;
        assert_eq!(
            organization_limit(&platform, "exemple").await,
            (48000, 131072, 2097152)
        );
    })
    .await;
}

async fn refusal(platform: &Platform, organizations: Value) -> String {
    let usecase = ImportUseCase::new(platform.pool.clone());
    let refusal = usecase.import(&directory(organizations)).await;
    refusal.unwrap_err().to_string()
}

#[tokio::test]
async fn what_the_organization_does_not_have_refuses_the_whole_file() {
    with_platform(async |platform| {
        platform.open_projects().await;
        let other = json!([{"id": "autre", "name": "Autre", "teams": [{
            "id": "ailleurs", "name": "Ailleurs", "members": [{"id": "tom", "name": "Tom Nguyen"}],
        }]}]);
        import(&platform.pool, other).await;
        for (project, expected) in [
            (json!({"id": "atelier"}), "exemple has no project atelier."),
            (
                json!({"id": "boutique", "teams": [{"id": "ailleurs", "role": "owner"}]}),
                "exemple has no team ailleurs.",
            ),
            (
                json!({"id": "boutique", "people": [{"id": "tom", "role": "owner"}]}),
                "exemple has no member tom.",
            ),
        ] {
            let mut organizations = teams();
            organizations[0]["name"] = json!("Autre nom");
            organizations[0]["projects"] = json!([project]);
            let refusal = refusal(&platform, organizations).await;
            assert!(refusal.contains(expected), "{refusal}");
            let name = "SELECT name FROM directory.organizations WHERE id = 'exemple'";
            assert_eq!(platform.text(name).await, "Exemple");
        }
        let elsewhere = json!([{"id": "autre", "name": "Autre", "teams": [
            {"id": "produit-web", "name": "Produit web", "members": []},
        ]}]);
        let refusal = refusal(&platform, elsewhere).await;
        assert!(
            refusal.contains("The team produit-web is in another organization."),
            "{refusal}"
        );
    })
    .await;
}

#[test]
fn a_quota_under_what_the_projects_receive_refuses_the_file() {
    let mut organizations = teams();
    organizations[0]["quota"]["memory"] = json!("31Gi");
    organizations[0]["projects"] = json!([boutique("16")]);
    let file = json!({ "organizations": organizations });
    let file: DirectoryFile = serde_json::from_value(file).unwrap();
    assert_eq!(
        Directory::try_from(file).unwrap_err().to_string(),
        "organization \"exemple\": its projects receive 32Gi of memory, more than its quota"
    );
}

#[tokio::test]
async fn an_import_without_a_quota_keeps_a_limit_raised_through_the_api() {
    with_platform(async |platform| {
        platform
            .cluster
            .set_node("lame-1", true, "64", "256Gi", "4Ti");
        let change = json!({"limit": {"cpu": "40", "memory": "128Gi", "storage": "2Ti"}});
        let path = "/organizations/exemple/quota";
        let (status, _) = platform.put("marc", path, change).await;
        assert_eq!(status, axum::http::StatusCode::OK);

        import(&platform.pool, without_an_organization_quota()).await;
        assert_eq!(
            organization_limit(&platform, "exemple").await,
            (40000, 131072, 2097152)
        );
    })
    .await;
}

#[tokio::test]
async fn a_quota_under_what_the_projects_already_received_changes_nothing() {
    with_platform(async |platform| {
        platform.open_projects().await;
        let mut organizations = teams();
        organizations[0]["quota"] = json!({"cpu": "20", "memory": "40Gi", "storage": "600Gi"});
        organizations[0]["teams"]
            .as_array_mut()
            .unwrap()
            .truncate(1);
        organizations[0]["teams"][0]["name"] = json!("Web");
        let refusal = refusal(&platform, organizations).await;
        assert!(refusal.contains("exemple"), "{refusal}");
        assert_eq!(
            organization_limit(&platform, "exemple").await,
            (32000, 131072, 2097152)
        );
        let name = "SELECT name FROM directory.teams WHERE id = 'produit-web'";
        assert_eq!(platform.text(name).await, "Produit web");
    })
    .await;
}

#[test]
fn the_example_file_is_valid() {
    let file = include_str!("../../../examples/teams.yaml");
    let (before, commented) = file.split_once("    # projects:\n").unwrap();
    let with_projects = format!(
        "{before}    projects:\n{}",
        commented.replace("    #   ", "      ")
    );
    for (file, projects) in [(file, 0), (&with_projects, 1)] {
        let file = serde_yaml_ng::from_str::<DirectoryFile>(file).unwrap();
        let directory = Directory::try_from(file).unwrap();
        assert_eq!(directory.organizations[0].projects.len(), projects);
    }
}

#[tokio::test]
async fn an_import_gives_no_role_to_someone_who_is_leaving() {
    with_platform(async |platform| {
        platform.open_project("Boutique").await;
        let file = json!([{"id": "exemple", "name": "Exemple", "teams": [], "projects": [
            {"id": "boutique", "people": [{"id": "lea", "role": "owner"}]},
        ]}]);
        let leave = [
            "DELETE FROM directory.members WHERE person_id = 'lea'",
            "DELETE FROM directory.project_people WHERE person_id = 'lea'",
            "DELETE FROM directory.organization_members WHERE person_id = 'lea'",
        ];
        let refusal = platform.during(&leave, refusal(&platform, file)).await;
        assert!(refusal.contains("exemple has no member lea."), "{refusal}");
        assert_eq!(
            platform.get("lea", "/projects/boutique").await.0,
            axum::http::StatusCode::NOT_FOUND
        );
    })
    .await;
}
