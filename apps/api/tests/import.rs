#![allow(clippy::unwrap_used)]

mod support;

use serde_json::json;
use support::{import, teams, with_platform};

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
            'rules', (SELECT jsonb_agg(r ORDER BY team_id) FROM quotas.rules r))::text";
        let before = platform.text(rows).await;
        import(&platform.pool, teams()).await;
        assert_eq!(platform.text(rows).await, before);
    })
    .await;
}

#[test]
fn the_example_file_is_valid() {
    let file = include_str!("../../../examples/teams.yaml");
    let file = serde_yaml_ng::from_str::<calada_core::domain::directory::file::DirectoryFile>(file);
    calada_core::domain::directory::Directory::try_from(file.unwrap()).unwrap();
}
