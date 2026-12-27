#![allow(clippy::unwrap_used)]

mod support;

use axum::http::{Method, StatusCode};
use calada_core::testing::Failure;
use serde_json::{Value, json};
use support::{Platform, with_platform};

fn boutique(name: &str) -> Value {
    json!({"team": "produit-web", "name": name})
}

async fn create(platform: &Platform, who: &str, name: &str) -> (StatusCode, Value) {
    platform.post(who, "/projects", boutique(name)).await
}

async fn names(platform: &Platform, who: &str) -> Vec<String> {
    let (status, body) = platform.get(who, "/projects").await;
    assert_eq!(status, StatusCode::OK);
    let items = body["items"].as_array().unwrap().iter();
    items
        .map(|project| project["name"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn an_owner_creates_a_project_and_the_team_sees_it() {
    with_platform(async |platform| {
        let (status, project) = create(&platform, "karim", " Boutique été ").await;
        assert_eq!(status, StatusCode::CREATED);
        let expected = json!({
            "id": "boutique-ete",
            "name": "Boutique été",
            "team": {"id": "produit-web", "name": "Produit web"},
            "organization": {"id": "exemple", "name": "Exemple"},
            "role": "owner",
        });
        assert_eq!(project, expected);

        let uid = platform
            .text("SELECT uid::text FROM directory.projects")
            .await;
        let labels = platform.cluster.labels("boutique-ete").unwrap();
        assert_eq!(labels, json!({"calada.cloud/project": uid}));

        create(&platform, "karim", "Atelier").await;
        create(&platform, "karim", "écran").await;
        assert_eq!(
            names(&platform, "lea").await,
            ["Atelier", "Boutique été", "écran"]
        );
        assert_eq!(names(&platform, "paul").await.len(), 3);

        assert_eq!(platform.audit().await.len(), 3);
        assert_eq!(
            platform.audit().await[0],
            json!({
                "actor": "karim", "action": "project.create", "outcome": "allowed",
                "team": "produit-web", "project": "boutique-ete", "service": null, "beneficiary": null, "error": null,
                "changes": [
                    {"path": "/team", "before": null, "after": "produit-web"},
                    {"path": "/name", "before": null, "after": "Boutique été"},
                ],
            })
        );
        assert_eq!(platform.pending().await, 0);
    })
    .await;
}

#[tokio::test]
async fn the_projects_of_another_team_do_not_exist() {
    with_platform(async |platform| {
        create(&platform, "karim", "Boutique").await;
        assert!(names(&platform, "samira").await.is_empty());
        assert!(names(&platform, "stranger").await.is_empty());

        let (status, theirs) = create(&platform, "samira", "Autre").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let nowhere = json!({"team": "nowhere", "name": "Autre"});
        assert_eq!(
            platform.post("samira", "/projects", nowhere).await,
            (status, theirs)
        );

        let audit = platform.audit().await;
        assert_eq!(audit.len(), 2);
        assert_eq!(audit[1]["outcome"], "refused");
        assert_eq!(
            audit[1]["error"],
            json!({"code": "forbidden", "details": {}})
        );
        assert_eq!(platform.cluster.labels("autre"), None);
    })
    .await;
}

#[tokio::test]
async fn the_infra_team_sees_and_creates_everywhere() {
    with_platform(async |platform| {
        let (status, project) = create(&platform, "marc", "Boutique").await;
        assert_eq!(
            (status, &project["role"]),
            (StatusCode::CREATED, &Value::Null)
        );
        assert_eq!(names(&platform, "marc").await, ["Boutique"]);
    })
    .await;
}

#[tokio::test]
async fn developers_and_viewers_do_not_create_projects() {
    with_platform(async |platform| {
        for who in ["lea", "paul"] {
            let (status, body) = create(&platform, who, "Boutique").await;
            assert_eq!(
                (status, &body["code"]),
                (StatusCode::FORBIDDEN, &json!("forbidden"))
            );
        }
        let audit = platform.audit().await;
        assert_eq!(audit.len(), 2);
        assert!(
            audit
                .iter()
                .all(|entry| entry["error"]["code"] == "forbidden")
        );
        assert_eq!(platform.cluster.labels("boutique"), None);
    })
    .await;
}

#[tokio::test]
async fn a_namespace_that_calada_did_not_create_is_never_taken_over() {
    with_platform(async |platform| {
        let theirs = json!({"calada.cloud/project": "someone-else"});
        platform.cluster.add_namespace("monitoring", json!({}));
        platform.cluster.add_namespace("boutique", theirs.clone());
        for name in [
            "Monitoring",
            "Boutique",
            "Default",
            "Kube system",
            "Calada",
            "granit",
        ] {
            let (status, body) = create(&platform, "marc", name).await;
            assert_eq!(status, StatusCode::CONFLICT, "{name}");
            assert_eq!(body["code"], "name_taken");
            assert_eq!(body["details"], json!({"takenBy": "project"}));
        }
        assert_eq!(platform.cluster.labels("boutique"), Some(theirs));
        assert_eq!(platform.cluster.labels("kube-system"), None);
        assert!(names(&platform, "marc").await.is_empty());
        let audit = platform.audit().await;
        assert_eq!(audit.len(), 6);
        assert!(audit.iter().all(|entry| entry["outcome"] == "refused"));
        assert_eq!(platform.pending().await, 0);
    })
    .await;
}

#[tokio::test]
async fn one_name_makes_one_project_even_when_asked_many_times_at_once() {
    with_platform(async |platform| {
        let requests = (0..12).map(|_| create(&platform, "karim", "Boutique"));
        let answers = futures::future::join_all(requests).await;
        let count = |code| answers.iter().filter(|(status, _)| *status == code).count();
        assert_eq!(count(StatusCode::CREATED), 1);
        assert_eq!(count(StatusCode::CONFLICT), 11);
        assert_eq!(names(&platform, "karim").await, ["Boutique"]);
        assert_eq!(platform.audit().await.len(), 12);
    })
    .await;
}

#[tokio::test]
async fn a_malformed_request_names_every_field_to_correct() {
    with_platform(async |platform| {
        for (body, paths) in [
            (
                json!({"team": "Produit", "name": "!"}),
                vec!["/team", "/name"],
            ),
            (json!({"team": "produit-web"}), vec![""]),
            (
                json!({"team": "produit-web", "name": "A", "id": "b"}),
                vec!["/id"],
            ),
            (json!({"team": "produit-web", "name": 1}), vec!["/name"]),
        ] {
            let (status, answer) = platform.post("karim", "/projects", body).await;
            assert_eq!(status, StatusCode::BAD_REQUEST);
            let fields = answer["details"]["fields"].as_array().unwrap();
            let found = fields.iter().map(|field| field["path"].as_str().unwrap());
            assert_eq!(found.collect::<Vec<_>>(), paths);
        }
        assert!(platform.audit().await.is_empty());
    })
    .await;
}

#[tokio::test]
async fn a_right_that_calada_lacks_is_a_failure_and_frees_the_name() {
    with_platform(async |platform| {
        platform.cluster.fail(Failure::Forbidden);
        let (status, _) = create(&platform, "karim", "Boutique").await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(platform.audit().await[0]["outcome"], "failed");

        platform.cluster.fail(None);
        assert_eq!(
            create(&platform, "karim", "Boutique").await.0,
            StatusCode::CREATED
        );
    })
    .await;
}

#[tokio::test]
async fn an_interrupted_creation_is_settled_later_and_only_once() {
    with_platform(async |platform| {
        for (failure, name, outcome) in [
            (Failure::LostAnswers, "Boutique", "allowed"),
            (Failure::Down, "Atelier", "failed"),
        ] {
            platform.cluster.fail(failure);
            let (status, body) = create(&platform, "karim", name).await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
            assert_eq!(body["code"], "unavailable");
            assert_eq!(platform.pending().await, 1);

            platform.cluster.fail(None);
            platform.usecase.settle_abandoned_creations().await.unwrap();
            assert_eq!(platform.pending().await, 1, "settled too early");

            platform.two_minutes_pass().await;
            platform.cluster.fail(Failure::Down);
            assert!(platform.usecase.settle_abandoned_creations().await.is_err());
            assert_eq!(platform.pending().await, 1, "settled without an answer");

            platform.cluster.fail(None);
            for _ in 0..2 {
                platform.usecase.settle_abandoned_creations().await.unwrap();
            }
            assert_eq!(platform.pending().await, 0);
            assert_eq!(platform.audit().await.last().unwrap()["outcome"], outcome);
        }
        assert_eq!(platform.audit().await.len(), 2);
        assert_eq!(names(&platform, "lea").await, ["Boutique"]);
    })
    .await;
}

#[tokio::test]
async fn without_a_database_nothing_is_listed_nor_created() {
    with_platform(async |platform| {
        platform.pool.close().await;
        for (method, body) in [
            (Method::GET, None),
            (Method::POST, Some(boutique("Boutique"))),
        ] {
            let (status, body) = platform.send("karim", method, "/projects", body).await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
            assert_eq!(body["code"], "unavailable");
        }
        assert_eq!(platform.cluster.labels("boutique"), None);
    })
    .await;
}

#[tokio::test]
async fn the_catalog_offers_only_databases() {
    with_platform(async |platform| {
        let (status, catalog) = platform.get("stranger", "/catalog").await;
        assert_eq!(status, StatusCode::OK);
        let items = catalog["items"].as_array().unwrap();
        let available = items
            .iter()
            .filter(|entry| entry["availability"] == "available");
        assert_eq!(available.count(), 1);
        assert_eq!(
            items[0],
            json!({
                "availability": "available",
                "id": "database",
                "category": "data",
                "title": "Base de données",
                "summary": "PostgreSQL 17 ou 18",
                "keywords": ["sql", "postgres", "table"],
                "suggestedName": "commandes-db",
                "sizes": {
                    "small": {"cpu": "1", "memory": "2Gi", "storage": "20Gi"},
                    "medium": {"cpu": "2", "memory": "4Gi", "storage": "50Gi"},
                    "large": {"cpu": "4", "memory": "16Gi", "storage": "200Gi"},
                },
                "fields": [{
                    "type": "choice",
                    "path": "/version",
                    "label": "Version",
                    "initial": "18",
                    "options": [
                        {"value": "18", "label": "PostgreSQL 18"},
                        {"value": "17", "label": "PostgreSQL 17"},
                    ],
                }],
            })
        );
    })
    .await;
}

#[tokio::test]
async fn an_audit_entry_is_erased_after_one_year_and_not_before() {
    with_platform(async |platform| {
        let sql = "INSERT INTO audit.entries (id, at, actor_id, actor_name, action, outcome)
                   SELECT gen_random_uuid(), now() - make_interval(days => days), days::text, 'Karim', 'project.create', 'allowed'
                   FROM unnest(ARRAY[367, 364, 0]) AS days";
        sqlx::query(sql).execute(&platform.pool).await.unwrap();
        let (one, other) = tokio::join!(
            platform.usecase.erase_expired_audit_entries(),
            platform.usecase.erase_expired_audit_entries(),
        );
        assert_eq!(one.unwrap() + other.unwrap(), 1);
        let kept = platform.audit().await;
        assert_eq!([&kept[0]["actor"], &kept[1]["actor"]], ["364", "0"]);
    })
    .await;
}

async fn give_the_organization(platform: &Platform, cpu_millicores: i64) {
    let sql = "UPDATE quotas.organization_limits SET cpu_millicores = $1";
    let query = sqlx::query(sql).bind(cpu_millicores);
    query.execute(&platform.pool).await.unwrap();
}

#[tokio::test]
async fn a_project_starts_with_a_quota_that_its_organization_still_has() {
    with_platform(async |platform| {
        give_the_organization(&platform, 3000).await;
        create(&platform, "karim", "Boutique").await;
        let (status, quota) = platform.get("paul", "/projects/boutique/quota").await;
        assert_eq!(status, StatusCode::OK);
        let start = json!({"cpu": "2", "memory": "4Gi", "storage": "20Gi"});
        assert_eq!(quota["limit"], start);
        let (_, organization) = platform.get("marc", "/organizations/exemple/quota").await;
        assert_eq!(organization["given"], start);

        let (status, body) = create(&platform, "karim", "Atelier").await;
        assert_eq!(
            (status, &body["code"]),
            (StatusCode::CONFLICT, &json!("capacity_exceeded"))
        );
        assert_eq!(body["message"], "The organization Exemple lacks 1 of cpu.");
        assert_eq!(platform.cluster.labels("atelier"), None);
        let last = platform.audit().await.pop().unwrap();
        assert_eq!(last["error"]["code"], "capacity_exceeded");
        assert_eq!(platform.pending().await, 0);
    })
    .await;
}

#[tokio::test]
async fn projects_created_at_once_never_receive_more_than_the_organization_has() {
    with_platform(async |platform| {
        give_the_organization(&platform, 7000).await;
        let names = ["a", "b", "c", "d", "e", "f"];
        let requests = names.map(|name| create(&platform, "karim", name));
        let answers = futures::future::join_all(requests).await;
        let count = |code| answers.iter().filter(|(status, _)| *status == code).count();
        assert_eq!(count(StatusCode::CREATED), 3);
        assert_eq!(count(StatusCode::CONFLICT), 3);
    })
    .await;
}

#[tokio::test]
async fn an_interrupted_project_creation_holds_its_quota_and_receives_it_later() {
    with_platform(async |platform| {
        give_the_organization(&platform, 3000).await;
        platform.cluster.fail(Failure::LostAnswers);
        create(&platform, "karim", "Boutique").await;
        platform.cluster.fail(None);
        let (_, body) = create(&platform, "karim", "Atelier").await;
        assert_eq!(body["code"], "capacity_exceeded");

        platform.two_minutes_pass().await;
        platform.usecase.settle_abandoned_creations().await.unwrap();
        let (_, quota) = platform.get("paul", "/projects/boutique/quota").await;
        assert_eq!(quota["limit"]["cpu"], "2");
    })
    .await;
}
