#![allow(clippy::unwrap_used)]

mod support;

use axum::http::StatusCode;
use calada_core::testing::Failure;
use serde_json::{Value, json};
use support::{Platform, import, teams, with_platform};

const EXEMPLE: &str = "/organizations/exemple";
const WEB: &str = "/teams/produit-web";
const RESEARCH: &str = "/teams/recherche";
const SERVICES: &str = "/projects/boutique/services";
const DATABASE: &str = "/projects/boutique/services/stats-db";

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

async fn with_boutique(test: impl AsyncFnOnce(Platform)) {
    with_an_owner(async |platform| {
        let project = json!({"team": "produit-web", "name": "Boutique"});
        let (status, _) = platform.post("karim", "/projects", project).await;
        assert_eq!(status, StatusCode::CREATED);
        test(platform).await;
    })
    .await;
}

fn resources(cpu: &str, memory: &str, storage: &str) -> Value {
    json!({"cpu": cpu, "memory": memory, "storage": storage})
}

fn team(name: &str, project: &str, owner: &str) -> Value {
    json!({
        "name": name, "organization": {"id": "exemple"},
        "project": {"name": project}, "owner": owner,
    })
}

async fn create(platform: &Platform, who: &str, body: Value) -> (StatusCode, Value) {
    platform.post(who, "/teams", body).await
}

async fn create_database(platform: &Platform) {
    let request = json!({
        "kind": "database", "name": "stats-db", "version": "18",
        "resources": resources("1", "2Gi", "10Gi"),
    });
    let (status, _) = platform.post("lea", SERVICES, request).await;
    assert_eq!(status, StatusCode::CREATED);
}

async fn given(platform: &Platform) -> Value {
    let (status, quota) = platform.get("marc", &format!("{EXEMPLE}/quota")).await;
    assert_eq!(status, StatusCode::OK);
    quota["given"].clone()
}

async fn rows(platform: &Platform) -> Value {
    let sql = "SELECT jsonb_build_object(
                   'teams', (SELECT count(*) FROM directory.teams),
                   'projects', (SELECT count(*) FROM directory.projects),
                   'members', (SELECT count(*) FROM directory.members),
                   'organizationMembers', (SELECT count(*) FROM directory.organization_members),
                   'limits', (SELECT count(*) FROM quotas.limits),
                   'pending', (SELECT count(*) FROM provisioning.pending_creations))";
    sqlx::query_scalar(sql)
        .fetch_one(&platform.pool)
        .await
        .unwrap()
}

async fn entries(platform: &Platform, action: &str) -> Vec<Value> {
    let sql = "SELECT jsonb_build_object('actor', actor_id, 'outcome', outcome,
                   'organization', organization_id, 'team', team_id, 'project', project_id,
                   'member', member_id, 'changes', changes, 'error', error->>'code')
               FROM audit.entries WHERE action = $1 ORDER BY at, id";
    let query = sqlx::query_scalar(sql).bind(action);
    query.fetch_all(&platform.pool).await.unwrap()
}

fn creation_changes(name: &str, project: &str, owner: &str) -> Value {
    let set = |path: &str, after: &str| json!({"path": path, "before": null, "after": after});
    json!([
        set("/name", name),
        set("/organization/id", "exemple"),
        set("/project/name", project),
        set("/owner", owner),
    ])
}

async fn sign_in(platform: &Platform, id: &str, name: &str) {
    let (status, _) = platform.get_as(id, name, "/session").await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn an_owner_of_an_organization_creates_a_team_with_its_project_and_its_owner() {
    with_an_owner(async |platform| {
        sign_in(&platform, "julie", "Julie Caron").await;
        let (status, created) = create(
            &platform,
            "olivia",
            team(" Recherche ", "Prototype", "julie"),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
        let expected = json!({
            "id": "recherche",
            "name": "Recherche",
            "organization": {"id": "exemple", "name": "Exemple"},
            "projects": [{"id": "prototype", "name": "Prototype"}],
            "members": [{"person": {"id": "julie", "name": "Julie Caron"}, "role": "owner"}],
        });
        assert_eq!(created, expected);
        assert_eq!(
            platform.get_as("julie", "Julie Caron", RESEARCH).await,
            (StatusCode::OK, expected)
        );

        let uid = platform
            .text("SELECT uid::text FROM directory.projects WHERE id = 'prototype'")
            .await;
        let labels = platform.cluster.labels("prototype").unwrap();
        assert_eq!(labels, json!({"calada.cloud/project": uid}));

        let (_, quota) = platform.get("julie", "/projects/prototype/quota").await;
        assert_eq!(quota["limit"], resources("2", "4Gi", "20Gi"));
        assert_eq!(given(&platform).await, resources("2", "4Gi", "20Gi"));
        let (status, rules) = platform.get("julie", "/projects/prototype/rules").await;
        assert_eq!(status, StatusCode::OK);
        let default = json!({"kind": "database", "mode": "free", "maximum": {"memory": "16Gi"}});
        assert_eq!(rules, json!({ "items": [default] }));

        let (_, organization) = platform.get("julie", EXEMPLE).await;
        assert_eq!(organization["role"], "member");

        let expected = json!({
            "actor": "olivia", "outcome": "allowed", "organization": "exemple",
            "team": "recherche", "project": null, "member": null, "error": null,
            "changes": creation_changes("Recherche", "Prototype", "julie"),
        });
        assert_eq!(entries(&platform, "team.create").await, [expected]);
        let joined = entries(&platform, "organization_member.set").await;
        assert_eq!(joined.len(), 1);
        assert_eq!(joined[0]["member"], "julie");
        assert_eq!(joined[0]["actor"], "olivia");
        assert_eq!(platform.pending().await, 0);
    })
    .await;
}

#[tokio::test]
async fn a_name_already_used_creates_nothing() {
    with_boutique(async |platform| {
        let before = rows(&platform).await;
        for (name, project, taken_by) in [
            ("Produit web", "Prototype", "team"),
            ("Données", "Prototype", "team"),
            ("Recherche", "Boutique", "project"),
            ("Recherche", "Default", "project"),
        ] {
            let (status, body) = create(&platform, "olivia", team(name, project, "lea")).await;
            assert_eq!(status, StatusCode::CONFLICT, "{name} {project}");
            assert_eq!(body["code"], "name_taken");
            assert_eq!(body["details"], json!({ "takenBy": taken_by }));
        }
        assert_eq!(rows(&platform).await, before);
        assert_eq!(platform.cluster.labels("prototype"), None);
        let written = entries(&platform, "team.create").await;
        assert_eq!(written.len(), 4);
        for entry in written {
            assert_eq!(entry["outcome"], "refused");
            assert_eq!(entry["team"], Value::Null);
            assert_eq!(entry["organization"], "exemple");
        }
    })
    .await;
}

#[tokio::test]
async fn a_namespace_that_kubernetes_refuses_leaves_nothing() {
    with_an_owner(async |platform| {
        sign_in(&platform, "julie", "Julie Caron").await;
        let before = rows(&platform).await;
        let request = team("Recherche", "Prototype", "julie");

        platform.cluster.add_namespace("prototype", json!({}));
        let (status, body) = create(&platform, "olivia", request.clone()).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(body["details"], json!({"takenBy": "project"}));
        assert_eq!(rows(&platform).await, before);

        platform.cluster.remove_namespace("prototype");
        platform.cluster.fail(Failure::Forbidden);
        let (status, _) = create(&platform, "olivia", request.clone()).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(rows(&platform).await, before);
        assert_eq!(platform.cluster.labels("prototype"), None);
        let written = entries(&platform, "team.create").await;
        assert_eq!(written[0]["outcome"], "refused");
        assert_eq!(written[1]["outcome"], "failed");
        assert_eq!(written[1]["team"], Value::Null);
        assert!(
            entries(&platform, "organization_member.set")
                .await
                .is_empty()
        );

        platform.cluster.fail(None);
        let (status, created) = create(&platform, "olivia", request).await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(created["id"], "recherche");
    })
    .await;
}

#[tokio::test]
async fn an_interrupted_team_creation_holds_its_quota_and_is_settled_later() {
    with_an_owner(async |platform| {
        sign_in(&platform, "julie", "Julie Caron").await;
        platform.cluster.fail(Failure::LostAnswers);
        let request = team("Recherche", "Prototype", "julie");
        let (status, _) = create(&platform, "olivia", request.clone()).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(platform.pending().await, 1);

        platform.cluster.fail(None);
        let (status, _) = create(&platform, "olivia", request).await;
        assert_eq!(status, StatusCode::CONFLICT);
        let project = json!({"team": "produit-web", "name": "Prototype"});
        let (status, _) = platform.post("karim", "/projects", project).await;
        assert_eq!(status, StatusCode::CONFLICT);
        let project = json!({"team": "produit-web", "name": "Boutique"});
        let (status, _) = platform.post("karim", "/projects", project).await;
        assert_eq!(status, StatusCode::CREATED);
        let limit = json!({"limit": resources("31", "4Gi", "20Gi")});
        let path = "/projects/boutique/quota";
        let (status, body) = platform.put("olivia", path, limit).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(body["code"], "capacity_exceeded");

        platform.two_minutes_pass().await;
        platform.usecase.settle_abandoned_creations().await.unwrap();
        assert_eq!(platform.pending().await, 0);
        let (status, found) = platform.get_as("julie", "Julie Caron", RESEARCH).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(found["projects"][0]["id"], "prototype");
        assert_eq!(found["members"][0]["person"]["name"], "Julie Caron");
        assert_eq!(
            entries(&platform, "team.create").await.last().unwrap()["outcome"],
            "allowed"
        );
    })
    .await;
}

#[tokio::test]
async fn an_organization_with_nothing_left_gets_no_team() {
    with_platform(async |platform| {
        let (status, _) = platform
            .post("marc", "/organizations", json!({"name": "Atelier"}))
            .await;
        assert_eq!(status, StatusCode::CREATED);
        let before = rows(&platform).await;
        let mut request = team("Recherche", "Prototype", "karim");
        request["organization"]["id"] = json!("atelier");
        let (status, body) = create(&platform, "marc", request).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(body["code"], "capacity_exceeded");
        assert_eq!(
            body["details"]["capacity"],
            json!({
                "available": resources("0", "0", "0"),
                "requested": resources("2", "4Gi", "20Gi"),
                "missing": resources("2", "4Gi", "20Gi"),
            })
        );
        assert_eq!(rows(&platform).await, before);
        assert_eq!(platform.cluster.labels("prototype"), None);
        assert_eq!(
            entries(&platform, "team.create").await[0]["error"],
            "capacity_exceeded"
        );
    })
    .await;
}

#[tokio::test]
async fn teams_created_at_once_never_receive_more_than_the_organization_has() {
    with_an_owner(async |platform| {
        platform.open_projects().await;
        let requests = ["a", "b", "c", "d", "e", "f"]
            .map(|name| create(&platform, "olivia", team(name, &format!("p-{name}"), "lea")));
        let answers = futures::future::join_all(requests).await;
        let count = |code| answers.iter().filter(|(status, _)| *status == code).count();
        assert_eq!(count(StatusCode::CREATED), 4);
        assert_eq!(count(StatusCode::CONFLICT), 2);
        assert_eq!(given(&platform).await, resources("32", "112Gi", "1604Gi"));
    })
    .await;
}

#[tokio::test]
async fn an_owner_who_does_not_exist_is_an_invalid_field() {
    with_an_owner(async |platform| {
        let before = rows(&platform).await;
        let (status, body) = create(
            &platform,
            "olivia",
            team("Recherche", "Prototype", "nobody"),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body["details"]["fields"][0]["path"], "/owner");
        assert_eq!(rows(&platform).await, before);
        assert!(entries(&platform, "team.create").await.is_empty());

        let request = json!({
            "name": "!", "organization": {"id": "A"}, "project": {"name": ""}, "owner": "",
        });
        let (status, body) = create(&platform, "olivia", request).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let fields = body["details"]["fields"].as_array().unwrap().iter();
        let paths = fields.map(|field| field["path"].as_str().unwrap());
        assert_eq!(
            paths.collect::<Vec<_>>(),
            ["/name", "/organization/id", "/project/name", "/owner"]
        );
    })
    .await;
}

#[tokio::test]
async fn only_owners_of_the_organization_and_the_infra_team_create_teams() {
    with_an_owner(async |platform| {
        let request = team("Recherche", "Prototype", "nobody");
        let (status, body) = create(&platform, "karim", request.clone()).await;
        assert_eq!(
            (status, &body["code"]),
            (StatusCode::FORBIDDEN, &json!("forbidden"))
        );
        let (status, body) = create(&platform, "stranger", request).await;
        assert_eq!(
            (status, &body["code"]),
            (StatusCode::NOT_FOUND, &json!("not_found"))
        );
        let written = entries(&platform, "team.create").await;
        assert_eq!(written.len(), 2);
        assert!(written.iter().all(|entry| entry["error"] == "forbidden"));

        let mut nowhere = team("Recherche", "Prototype", "lea");
        nowhere["organization"]["id"] = json!("nowhere");
        assert_eq!(
            create(&platform, "marc", nowhere).await.0,
            StatusCode::NOT_FOUND
        );
        let (status, _) = create(&platform, "marc", team("Recherche", "Prototype", "lea")).await;
        assert_eq!(status, StatusCode::CREATED);
    })
    .await;
}

#[tokio::test]
async fn a_team_with_a_database_or_the_data_of_a_deleted_one_is_not_deleted() {
    with_boutique(async |platform| {
        create_database(&platform).await;
        for _ in 0..2 {
            let (status, body) = platform.delete("olivia", WEB).await;
            assert_eq!(status, StatusCode::CONFLICT);
            assert_eq!(body["code"], "not_empty");
            assert_eq!(platform.get("karim", WEB).await.0, StatusCode::OK);
            platform.delete("lea", DATABASE).await;
        }
        assert!(
            platform
                .cluster
                .deleted_service("boutique", "stats-db")
                .is_some()
        );
        platform.cluster.erase("boutique", "stats-db");
        let (status, _) = platform.delete("olivia", WEB).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
    })
    .await;
}

#[tokio::test]
async fn a_team_with_a_pending_creation_or_a_silent_platform_is_not_deleted() {
    with_boutique(async |platform| {
        platform.cluster.fail(Failure::Down);
        let (status, _) = platform.delete("olivia", WEB).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        let project = json!({"team": "produit-web", "name": "Atelier"});
        platform.post("karim", "/projects", project).await;
        platform.cluster.fail(None);
        assert_eq!(platform.pending().await, 1);

        let (status, body) = platform.delete("olivia", WEB).await;
        assert_eq!(
            (status, &body["code"]),
            (StatusCode::CONFLICT, &json!("not_empty"))
        );
        let written = entries(&platform, "team.delete").await;
        assert_eq!(written[0]["outcome"], "failed");
        assert_eq!(written[1]["outcome"], "refused");
    })
    .await;
}

#[tokio::test]
async fn an_empty_team_leaves_the_quota_of_its_projects_and_its_audit_entries_behind() {
    with_boutique(async |platform| {
        assert_eq!(given(&platform).await, resources("2", "4Gi", "20Gi"));
        assert_eq!(
            platform.delete("olivia", WEB).await,
            (StatusCode::NO_CONTENT, Value::Null)
        );
        assert_eq!(platform.get("marc", WEB).await.0, StatusCode::NOT_FOUND);
        assert_eq!(platform.delete("marc", WEB).await.0, StatusCode::NOT_FOUND);
        assert_eq!(given(&platform).await, resources("0", "0", "0"));

        let (_, projects) = platform.get("marc", "/projects").await;
        assert_eq!(projects["items"], json!([]));
        assert!(platform.cluster.labels("boutique").is_some());
        for path in ["/platform", "/quotas", "/organization-quotas", "/services"] {
            assert_eq!(platform.get("marc", path).await.0, StatusCode::OK, "{path}");
        }

        let (status, organization) = platform.get("lea", EXEMPLE).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(organization["role"], "member");
        let members = organization["members"].as_array().unwrap();
        assert_eq!(members.len(), 5);

        for action in ["project.create", "team.delete"] {
            let path = format!("/audit-log?action={action}");
            let (status, page) = platform.get("marc", &path).await;
            assert_eq!(status, StatusCode::OK);
            let team = json!({"id": "produit-web", "name": "Produit web"});
            assert_eq!(page["items"][0]["team"], team, "{action}");
        }
        let written = entries(&platform, "team.delete").await;
        assert_eq!(
            written,
            [json!({
                "actor": "olivia", "outcome": "allowed", "organization": "exemple",
                "team": "produit-web", "project": null, "member": null, "changes": [],
                "error": null,
            })]
        );
    })
    .await;
}

#[tokio::test]
async fn the_identifiers_of_a_deleted_team_and_of_its_projects_are_not_given_again() {
    with_boutique(async |platform| {
        platform.delete("olivia", WEB).await;
        let (status, created) = create(
            &platform,
            "olivia",
            team("Produit web", "Boutique", "karim"),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(created["id"], "produit-web-2");
        assert_eq!(created["projects"][0]["id"], "boutique-2");
        assert!(platform.cluster.labels("boutique-2").is_some());

        let again = create(&platform, "olivia", team("Produit web", "Autre", "karim")).await;
        assert_eq!(again.0, StatusCode::CONFLICT);
        let project = json!({"team": "produit-web-2", "name": "Boutique"});
        let (status, _) = platform.post("karim", "/projects", project).await;
        assert_eq!(status, StatusCode::CONFLICT);

        platform.delete("olivia", "/teams/produit-web-2").await;
        let project = json!({"team": "donnees", "name": "Boutique"});
        let (status, project) = platform.post("samira", "/projects", project).await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(project["id"], "boutique-3");
    })
    .await;
}

#[tokio::test]
async fn only_owners_of_the_organization_and_the_infra_team_delete_teams() {
    with_an_owner(async |platform| {
        for who in ["karim", "lea", "samira"] {
            let (status, body) = platform.delete(who, WEB).await;
            assert_eq!(
                (status, &body["code"]),
                (StatusCode::FORBIDDEN, &json!("forbidden")),
                "{who}"
            );
        }
        let (status, _) = platform.delete("stranger", WEB).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let written = entries(&platform, "team.delete").await;
        assert_eq!(written.len(), 4);
        assert!(written.iter().all(|entry| entry["error"] == "forbidden"));
        let (status, _) = platform.delete("marc", WEB).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
    })
    .await;
}
