#![allow(clippy::unwrap_used)]

mod support;

use axum::http::StatusCode;
use serde_json::{Value, json};
use support::{Platform, import, teams, with_platform};

const WEB: &str = "/teams/produit-web";

async fn with_an_owner(test: impl AsyncFnOnce(Platform)) {
    with_platform(async |platform| {
        let mut organizations = teams();
        organizations[0]["members"] =
            json!([{"id": "olivia", "name": "Olivia Roux", "role": "owner"}]);
        import(&platform.pool, organizations).await;
        test(platform).await;
    })
    .await;
}

fn team(name: &str) -> Value {
    json!({"organization": "exemple", "name": name})
}

async fn create(platform: &Platform, who: &str, body: Value) -> (StatusCode, Value) {
    platform.post(who, "/teams", body).await
}

async fn entries(platform: &Platform, action: &str) -> Vec<Value> {
    let sql = "SELECT jsonb_build_object('actor', actor_id, 'outcome', outcome,
                   'organization', organization_id, 'team', team_id, 'project', project_id,
                   'member', member_id, 'changes', changes, 'error', error->>'code')
               FROM audit.entries WHERE action = $1 ORDER BY at, id";
    let query = sqlx::query_scalar(sql).bind(action);
    query.fetch_all(&platform.pool).await.unwrap()
}

#[tokio::test]
async fn an_owner_of_an_organization_creates_an_empty_team() {
    with_an_owner(async |platform| {
        let (status, created) = create(&platform, "olivia", team(" Recherche ")).await;
        assert_eq!(status, StatusCode::CREATED);
        let expected = json!({
            "id": "recherche",
            "name": "Recherche",
            "organization": {"id": "exemple", "name": "Exemple"},
            "projects": [],
            "members": [],
        });
        assert_eq!(created, expected);
        assert_eq!(
            platform.get("lea", "/teams/recherche").await,
            (StatusCode::OK, expected)
        );
        assert_eq!(
            entries(&platform, "team.create").await,
            [json!({
                "actor": "olivia", "outcome": "allowed", "organization": "exemple",
                "team": "recherche", "project": null, "member": null, "error": null,
                "changes": [
                    {"path": "/organization", "before": null, "after": "exemple"},
                    {"path": "/name", "before": null, "after": "Recherche"},
                ],
            })]
        );
    })
    .await;
}

#[tokio::test]
async fn a_name_already_used_creates_nothing() {
    with_an_owner(async |platform| {
        for name in ["Produit web", "Donnees"] {
            let (status, body) = create(&platform, "olivia", team(name)).await;
            assert_eq!(status, StatusCode::CONFLICT, "{name}");
            assert_eq!(body["code"], "name_taken");
            assert_eq!(body["details"], json!({"takenBy": "team"}));
        }
        let count = "SELECT count(*)::text FROM directory.teams";
        assert_eq!(platform.text(count).await, "2");
        let written = entries(&platform, "team.create").await;
        assert_eq!(written.len(), 2);
        for entry in written {
            assert_eq!(entry["outcome"], "refused");
            assert_eq!(entry["team"], Value::Null);
            assert_eq!(entry["organization"], "exemple");
        }
    })
    .await;
}

#[tokio::test]
async fn one_name_makes_one_team_even_when_asked_many_times_at_once() {
    with_an_owner(async |platform| {
        let requests = (0..8).map(|_| create(&platform, "olivia", team("Recherche")));
        let answers = futures::future::join_all(requests).await;
        let created = answers
            .iter()
            .filter(|(status, _)| *status == StatusCode::CREATED);
        assert_eq!(created.count(), 1);
    })
    .await;
}

#[tokio::test]
async fn a_malformed_request_names_every_field_to_correct() {
    with_an_owner(async |platform| {
        for (body, paths) in [
            (
                json!({"organization": "A", "name": "!"}),
                vec!["/organization", "/name"],
            ),
            (json!({"name": "Recherche"}), vec![""]),
            (
                json!({"organization": "exemple", "name": "A", "owner": "lea"}),
                vec!["/owner"],
            ),
        ] {
            let (status, answer) = create(&platform, "olivia", body).await;
            assert_eq!(status, StatusCode::BAD_REQUEST);
            let fields = answer["details"]["fields"].as_array().unwrap().iter();
            let found = fields.map(|field| field["path"].as_str().unwrap());
            assert_eq!(found.collect::<Vec<_>>(), paths);
        }
        assert!(entries(&platform, "team.create").await.is_empty());
    })
    .await;
}

#[tokio::test]
async fn only_owners_of_the_organization_and_the_infra_team_create_teams() {
    with_an_owner(async |platform| {
        for (who, expected) in [
            ("karim", StatusCode::FORBIDDEN),
            ("stranger", StatusCode::NOT_FOUND),
        ] {
            let (status, _) = create(&platform, who, team("Recherche")).await;
            assert_eq!(status, expected, "{who}");
        }
        let written = entries(&platform, "team.create").await;
        assert_eq!(written.len(), 2);
        assert!(written.iter().all(|entry| entry["error"] == "forbidden"));

        let nowhere = json!({"organization": "nowhere", "name": "Recherche"});
        let (status, _) = create(&platform, "marc", nowhere).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let (status, _) = create(&platform, "marc", team("Recherche")).await;
        assert_eq!(status, StatusCode::CREATED);
    })
    .await;
}

#[tokio::test]
async fn a_deleted_team_takes_its_roles_and_leaves_the_projects() {
    with_an_owner(async |platform| {
        platform.create_project("samira", "Statistiques").await;
        let path = "/projects/statistiques/teams/produit-web";
        let (status, _) = platform
            .put("samira", path, json!({"role": "viewer"}))
            .await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        let project = "/projects/statistiques";
        assert_eq!(platform.get("lea", project).await.0, StatusCode::OK);

        assert_eq!(
            platform.delete("olivia", WEB).await,
            (StatusCode::NO_CONTENT, Value::Null)
        );
        assert_eq!(platform.get("marc", WEB).await.0, StatusCode::NOT_FOUND);
        assert_eq!(platform.delete("marc", WEB).await.0, StatusCode::NOT_FOUND);
        assert_eq!(platform.get("lea", project).await.0, StatusCode::NOT_FOUND);
        let (status, kept) = platform.get("samira", project).await;
        assert_eq!((status, &kept["teams"]), (StatusCode::OK, &json!([])));
        assert!(platform.cluster.labels("statistiques").is_some());
        let (status, organization) = platform.get("lea", "/organizations/exemple").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(organization["members"].as_array().unwrap().len(), 5);

        let entry = |project: Value, changes: Value| {
            json!({
                "actor": "olivia", "outcome": "allowed", "organization": "exemple",
                "team": "produit-web", "project": project, "member": null, "changes": changes,
                "error": null,
            })
        };
        let lost = json!([{"path": "/role", "before": "viewer", "after": null}]);
        assert_eq!(
            entries(&platform, "project_role.remove").await,
            [entry(json!("statistiques"), lost)]
        );
        assert_eq!(
            entries(&platform, "team.delete").await,
            [entry(Value::Null, json!([]))]
        );
        let (_, page) = platform.get("marc", "/audit-log?action=team.delete").await;
        let team = json!({"id": "produit-web", "name": "Produit web"});
        assert_eq!(page["items"][0]["team"], team);
    })
    .await;
}

#[tokio::test]
async fn the_identifier_of_a_deleted_team_is_not_given_again() {
    with_an_owner(async |platform| {
        platform.delete("olivia", WEB).await;
        let (status, created) = create(&platform, "olivia", team("Produit web")).await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(created["id"], "produit-web-2");
        let (status, _) = create(&platform, "olivia", team("Produit web")).await;
        assert_eq!(status, StatusCode::CONFLICT);
    })
    .await;
}

#[tokio::test]
async fn only_owners_of_the_organization_and_the_infra_team_delete_teams() {
    with_an_owner(async |platform| {
        for (who, expected) in [
            ("karim", StatusCode::FORBIDDEN),
            ("samira", StatusCode::FORBIDDEN),
            ("stranger", StatusCode::NOT_FOUND),
        ] {
            assert_eq!(platform.delete(who, WEB).await.0, expected, "{who}");
        }
        let written = entries(&platform, "team.delete").await;
        assert_eq!(written.len(), 3);
        assert!(written.iter().all(|entry| entry["error"] == "forbidden"));
        let (status, _) = platform.delete("marc", WEB).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
    })
    .await;
}
