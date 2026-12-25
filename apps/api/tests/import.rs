#![allow(clippy::unwrap_used)]

mod support;

use serde_json::json;
use support::{import, teams, with_platform};

#[tokio::test]
async fn an_import_replaces_the_teams_of_the_file_and_no_other() {
    with_platform(async |platform| {
        let project = json!({"team": "produit-web", "name": "Boutique"});
        platform.post("karim", "/projects", project).await;

        let mut teams = teams();
        let web = &mut teams[0]["teams"][0];
        web["name"] = json!("Web");
        web["members"] = json!([{"id": "lea", "name": "Léa Martin", "role": "owner"}]);
        web.as_object_mut().unwrap().remove("maximum");
        teams[0]["teams"].as_array_mut().unwrap().pop();
        let report = import(&platform.pool, teams).await;
        assert_eq!(report.imported, 1);
        assert_eq!(report.not_in_the_file[0].as_str(), "donnees");

        let (_, seen) = platform.get("lea", "/projects").await;
        assert_eq!(seen["items"][0]["role"], "owner");
        assert_eq!(seen["items"][0]["team"]["name"], "Web");
        let (_, seen) = platform.get("karim", "/projects").await;
        assert_eq!(seen["items"], json!([]));

        let kept =
            "SELECT string_agg(person_id, ',') FROM directory.members WHERE team_id = 'donnees'";
        assert_eq!(platform.text(kept).await, "samira");
        let rules = "SELECT count(*)::text FROM quotas.rules";
        assert_eq!(platform.text(rules).await, "0");
    })
    .await;
}

#[test]
fn the_example_file_is_valid() {
    let file = include_str!("../../../examples/teams.yaml");
    let file = serde_yaml_ng::from_str::<calada_core::domain::directory::file::DirectoryFile>(file);
    calada_core::domain::directory::Directory::try_from(file.unwrap()).unwrap();
}
