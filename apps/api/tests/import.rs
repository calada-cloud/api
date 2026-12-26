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

fn without_an_organization_quota() -> Value {
    let mut organizations = teams();
    organizations[0].as_object_mut().unwrap().remove("quota");
    organizations
}

#[tokio::test]
async fn an_import_adds_and_updates_but_never_removes() {
    with_platform(async |platform| {
        let project = json!({"team": "produit-web", "name": "Boutique"});
        platform.post("karim", "/projects", project).await;

        let mut teams = teams();
        let web = &mut teams[0]["teams"][0];
        web["name"] = json!("Web");
        web["members"] = json!([
            {"id": "lea", "name": "Léa Martin", "role": "owner"},
            {"id": "tom", "name": "Tom Nguyen", "role": "viewer"},
        ]);
        web["quota"]["cpu"] = json!("20");
        web.as_object_mut().unwrap().remove("maximum");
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
            assert_eq!(seen["items"][0]["team"]["name"], "Web");
        }
        for (sql, expected) in [
            (
                "SELECT cpu_millicores::text FROM quotas.limits WHERE team_id = 'produit-web'",
                "20000",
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
        let rows = "SELECT jsonb_build_object(
            'people', (SELECT jsonb_agg(p ORDER BY id) FROM directory.people p),
            'teams', (SELECT jsonb_agg(t ORDER BY id) FROM directory.teams t),
            'organization_members', (SELECT jsonb_agg(o ORDER BY person_id) FROM directory.organization_members o),
            'members', (SELECT jsonb_agg(m ORDER BY person_id) FROM directory.members m),
            'limits', (SELECT jsonb_agg(l ORDER BY team_id) FROM quotas.limits l),
            'organization_limits', (SELECT jsonb_agg(q ORDER BY organization_id) FROM quotas.organization_limits q),
            'rules', (SELECT jsonb_agg(r ORDER BY team_id) FROM quotas.rules r))::text";
        let before = platform.text(rows).await;
        import(&platform.pool, teams()).await;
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
async fn without_a_quota_an_organization_has_what_its_teams_received() {
    with_platform(async |platform| {
        let team = |id: &str, cpu: &str| {
            json!({
                "id": id, "name": id,
                "members": [{"id": "ines", "name": "Inès Morel", "role": "owner"}],
                "quota": {"cpu": cpu, "memory": "1Gi", "storage": "2Gi"},
            })
        };
        let organizations =
            |teams: Value| json!([{"id": "autre", "name": "Autre", "teams": teams}]);
        import(&platform.pool, organizations(json!([]))).await;
        assert_eq!(organization_limit(&platform, "autre").await, (0, 0, 0));

        let both = json!([team("atelier", "1"), team("forge", "2")]);
        import(&platform.pool, organizations(both)).await;
        assert_eq!(
            organization_limit(&platform, "autre").await,
            (3000, 2048, 4096)
        );

        let mut lower = without_an_organization_quota();
        lower[0]["teams"][0]["quota"]["cpu"] = json!("40");
        import(&platform.pool, lower).await;
        assert_eq!(
            organization_limit(&platform, "exemple").await,
            (48000, 131072, 2097152)
        );
    })
    .await;
}

#[test]
fn a_quota_under_what_the_teams_receive_refuses_the_file() {
    let mut organizations = teams();
    organizations[0]["quota"]["memory"] = json!("95Gi");
    let file = json!({ "organizations": organizations });
    let file: DirectoryFile = serde_json::from_value(file).unwrap();
    assert_eq!(
        Directory::try_from(file).unwrap_err().to_string(),
        "organization \"exemple\": its teams receive 96Gi of memory, more than its quota"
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
async fn a_quota_under_what_the_teams_already_received_changes_nothing() {
    with_platform(async |platform| {
        let mut organizations = teams();
        organizations[0]["quota"] = json!({"cpu": "20", "memory": "40Gi", "storage": "600Gi"});
        organizations[0]["teams"]
            .as_array_mut()
            .unwrap()
            .truncate(1);
        organizations[0]["teams"][0]["name"] = json!("Web");
        let file = json!({ "organizations": organizations });
        let file: DirectoryFile = serde_json::from_value(file).unwrap();
        let directory = Directory::try_from(file).unwrap();

        let usecase = ImportUseCase::new(platform.pool.clone());
        let refusal = usecase.import(&directory).await.unwrap_err();
        assert!(refusal.to_string().contains("exemple"), "{refusal}");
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
    let file = serde_yaml_ng::from_str::<DirectoryFile>(file);
    Directory::try_from(file.unwrap()).unwrap();
}
