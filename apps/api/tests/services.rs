#![allow(clippy::unwrap_used)]

mod support;

use axum::http::StatusCode;
use calada_core::{domain::service::connection::DatabaseSignIn, testing::Failure};
use futures::future::join_all;
use serde_json::{Value, json};
use support::{Platform, with_platform, with_sign_in};

const SERVICES: &str = "/projects/boutique/services";

fn database(name: &str, cpu: &str, memory: &str, storage: &str) -> Value {
    json!({
        "kind": "database",
        "name": name,
        "version": "18",
        "resources": {"cpu": cpu, "memory": memory, "storage": storage},
    })
}

fn small(name: &str) -> Value {
    database(name, "2", "4Gi", "50Gi")
}

/// Karim's team, with the project Boutique.
async fn with_boutique(test: impl AsyncFnOnce(Platform)) {
    with_platform(async |platform| {
        add_project(&platform, "karim", "produit-web", "Boutique").await;
        test(platform).await;
    })
    .await;
}

async fn add_project(platform: &Platform, who: &str, team: &str, name: &str) {
    let project = json!({"team": team, "name": name});
    let (status, _) = platform.post(who, "/projects", project).await;
    assert_eq!(status, StatusCode::CREATED);
    platform.enlarge(&name.to_lowercase()).await;
}

async fn service_entries(platform: &Platform) -> Vec<Value> {
    let entries = platform.audit().await.into_iter();
    entries
        .filter(|entry| entry["action"] == "service.create")
        .collect()
}

#[tokio::test]
async fn a_developer_creates_a_database_and_sees_it_go_online() {
    with_boutique(async |platform| {
        let mut request = small("commandes-db");
        request["copies"] = json!(2);
        request["backupSettings"] = json!({"retentionDays": 30});
        let (status, created) = platform.post("lea", SERVICES, request).await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(
            created,
            json!({
                "kind": "database",
                "project": "boutique",
                "name": "commandes-db",
                "version": "18",
                "copies": 2,
                "readyCopies": 0,
                "resources": {"cpu": "2", "memory": "4Gi", "storage": "50Gi"},
                "usage": null,
                "availability": "starting",
                "lastRequest": {"state": "pending", "reason": null},
                "backup": {"state": "unconfirmed", "lastBackupAt": null},
                "createdAt": "2026-12-25T09:12:00Z",
                "createdBy": {"id": "lea", "name": "Léa Martin"},
                "endpoint": null,
                "connection": null,
                "access": {"state": "unconfirmed", "items": []},
                "backups": [],
                "backupSettings": {"enabled": true, "schedule": "0 3 * * *", "retentionDays": 30},
                "retainDays": 7,
                "restoredFrom": null,
            })
        );
        let postgres = platform
            .cluster
            .postgres("boutique", "commandes-db")
            .unwrap();
        assert_eq!(
            postgres["spec"],
            json!({
                "version": "18",
                "replicas": 2,
                "resources": {"cpu": "2", "memory": "4Gi", "storage": "50Gi"},
                "backup": {"enabled": true, "schedule": "0 3 * * *", "retentionDays": 30},
                "deletion": {"retainDays": 7},
            })
        );

        let condition = |kind: &str, status: &str, reason: &str| {
            json!({
                "type": kind, "status": status, "reason": reason, "message": "",
                "observedGeneration": 1, "lastTransitionTime": "2026-12-25T09:13:00Z",
            })
        };
        let running = json!({
            "observedGeneration": 1,
            "conditions": [
                condition("Accepted", "True", "Applied"),
                condition("Ready", "True", "Running"),
                condition("BackedUp", "False", "NotImplemented"),
            ],
            "endpoint": {"host": "commandes-db-rw.boutique.svc", "port": 5432},
            "version": "18",
            "readyReplicas": 2,
        });
        platform
            .cluster
            .set_status("boutique", "commandes-db", running);
        let path = format!("{SERVICES}/commandes-db");
        for who in ["lea", "paul", "marc"] {
            let (status, seen) = platform.get(who, &path).await;
            assert_eq!(
                (status, &seen["availability"]),
                (StatusCode::OK, &json!("online"))
            );
            assert_eq!(seen["readyCopies"], 2);
            assert_eq!(seen["lastRequest"]["state"], "applied");
            assert_eq!(
                seen["backup"],
                json!({"state": "missing", "lastBackupAt": null})
            );
            assert_eq!(seen["endpoint"]["host"], "commandes-db-rw.boutique.svc");
            assert_eq!(seen["createdBy"]["name"], "Léa Martin");
        }

        let entries = service_entries(&platform).await;
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0]["outcome"], "allowed");
        assert_eq!(entries[0]["actor"], "lea");
        assert_eq!(entries[0]["service"], "commandes-db");
        let memory = json!({"path": "/resources/memory", "before": null, "after": "4Gi"});
        assert!(entries[0]["changes"].as_array().unwrap().contains(&memory));
        assert_eq!(platform.pending().await, 0);
    })
    .await;
}

/// What the API says of a database that runs `version`, with this address outside the platform.
async fn connection(sign_in: Option<DatabaseSignIn>, version: &str, outside: Value) -> Value {
    let mut connection = Value::Null;
    with_sign_in(sign_in, async |platform| {
        add_project(&platform, "karim", "produit-web", "Boutique").await;
        let mut request = small("commandes-db");
        request["version"] = json!(version);
        let (status, _) = platform.post("lea", SERVICES, request).await;
        assert_eq!(status, StatusCode::CREATED);
        let running = json!({
            "observedGeneration": 1,
            "endpoint": {"host": "commandes-db-rw.boutique.svc", "port": 5432},
            "externalEndpoint": outside,
            "version": version,
        });
        platform
            .cluster
            .set_status("boutique", "commandes-db", running);
        let path = format!("{SERVICES}/commandes-db");
        let (status, mut seen) = platform.get("paul", &path).await;
        assert_eq!(status, StatusCode::OK);
        connection = seen["connection"].take();
    })
    .await;
    connection
}

#[tokio::test]
async fn a_database_says_how_to_connect_only_when_it_would_work() {
    let issuer = "https://id.example.org/realms/calada";
    let sign_in = || DatabaseSignIn::new(issuer.to_owned(), "psql".to_owned());
    let host = "commandes-db.boutique.db.example.org";
    let outside = json!({"host": host, "port": 5432});
    let complete = json!({
        "host": host, "port": 5432, "database": "app", "issuer": issuer, "clientId": "psql",
    });
    let (open, old, inside_only, not_configured) = tokio::join!(
        connection(sign_in(), "18", outside.clone()),
        connection(sign_in(), "17", outside.clone()),
        connection(sign_in(), "18", Value::Null),
        connection(None, "18", outside.clone()),
    );
    assert_eq!(open, complete);
    assert_eq!(old, Value::Null);
    assert_eq!(inside_only, Value::Null);
    assert_eq!(not_configured, Value::Null);
}

#[tokio::test]
async fn a_database_made_with_kubectl_is_listed_and_counted() {
    with_boutique(async |platform| {
        let spec = json!({
            "version": "17",
            "resources": {"cpu": "14", "memory": "1Gi", "storage": "1Gi"},
            "access": [
                {"kind": "User", "name": "lea", "role": "read"},
                {"kind": "Application", "name": "boutique-api", "role": "write"},
            ],
        });
        platform.cluster.add_postgres("boutique", "zoo-db", spec);
        platform.post("lea", SERVICES, small("a-db")).await;

        let (_, listed) = platform.get("paul", SERVICES).await;
        let names = listed["items"].as_array().unwrap().iter();
        assert_eq!(
            names.map(|it| &it["name"]).collect::<Vec<_>>(),
            ["a-db", "zoo-db"]
        );
        assert_eq!(listed["items"][1]["availability"], "unknown");

        let (_, seen) = platform.get("paul", &format!("{SERVICES}/zoo-db")).await;
        assert_eq!(seen["createdBy"], Value::Null);
        assert_eq!(seen["access"]["items"][0]["name"], "Léa Martin");
        assert_eq!(seen["access"]["items"][1]["name"], "boutique-api");

        let (status, body) = platform.post("lea", SERVICES, small("b-db")).await;
        assert_eq!(
            (status, &body["code"]),
            (StatusCode::CONFLICT, &json!("quota_exceeded"))
        );
        assert_eq!(body["details"]["quota"]["used"]["cpu"], "16");
        assert_eq!(body["details"]["quota"]["missing"]["cpu"], "2");
        assert_eq!(body["details"]["quota"]["missing"]["memory"], "0");
    })
    .await;
}

#[tokio::test]
async fn simultaneous_creations_never_exceed_the_quota() {
    with_boutique(async |platform| {
        add_project(&platform, "karim", "produit-web", "Atelier").await;
        // Each project has 32Gi: room for 4 databases of 8Gi.
        let requests = (0..16).map(|number| {
            let project = ["boutique", "atelier"][number % 2];
            let who = ["karim", "lea", "marc"][number % 3];
            let request = database(&format!("db-{number}"), "1", "8Gi", "10Gi");
            let platform = &platform;
            async move {
                let path = format!("/projects/{project}/services");
                platform.post(who, &path, request).await
            }
        });
        let answers = join_all(requests).await;
        let count = |code| answers.iter().filter(|(status, _)| *status == code).count();
        assert_eq!(count(StatusCode::CREATED), 8);
        assert_eq!(count(StatusCode::CONFLICT), 8);
        for project in ["boutique", "atelier"] {
            let (_, quota) = platform
                .get("lea", &format!("/projects/{project}/quota"))
                .await;
            assert_eq!(quota["used"]["memory"], "32Gi", "{project}");
        }

        let entries = service_entries(&platform).await;
        let refused = entries.iter().filter(|entry| entry["outcome"] == "refused");
        assert_eq!((entries.len(), refused.count()), (16, 8));
        assert_eq!(platform.pending().await, 0);
    })
    .await;
}

#[tokio::test]
async fn every_copy_counts_for_the_quota_and_for_the_maximum() {
    with_boutique(async |platform| {
        let mut request = database("commandes-db", "1", "12Gi", "10Gi");
        request["copies"] = json!(2);
        let (status, body) = platform.post("lea", SERVICES, request).await;
        assert_eq!(
            (status, &body["code"]),
            (StatusCode::CONFLICT, &json!("maximum_exceeded"))
        );
        assert_eq!(body["details"]["maximum"], json!({"memory": "16Gi"}));
        assert_eq!(body["details"]["requested"], json!({"memory": "24Gi"}));

        let mut request = database("commandes-db", "4", "1Gi", "10Gi");
        request["copies"] = json!(5);
        let (_, body) = platform.post("lea", SERVICES, request).await;
        assert_eq!(body["details"]["quota"]["requested"]["cpu"], "20");
        assert_eq!(body["details"]["quota"]["missing"]["cpu"], "4");

        sqlx::query("UPDATE quotas.rules SET mode = 'free'")
            .execute(&platform.pool)
            .await
            .unwrap();
        let mut request = database("commandes-db", "1", "12Gi", "10Gi");
        request["copies"] = json!(2);
        let (status, _) = platform.post("lea", SERVICES, request).await;
        assert_eq!(status, StatusCode::CREATED);
    })
    .await;
}

#[tokio::test]
async fn a_name_is_used_once_in_a_project() {
    with_boutique(async |platform| {
        add_project(&platform, "karim", "produit-web", "Atelier").await;
        let requests = (0..5).map(|_| platform.post("lea", SERVICES, small("commandes-db")));
        let answers = join_all(requests).await;
        let created = answers
            .iter()
            .filter(|(status, _)| *status == StatusCode::CREATED);
        assert_eq!(created.count(), 1);
        let (_, body) = platform.post("lea", SERVICES, small("commandes-db")).await;
        assert_eq!(body["code"], "name_taken");
        assert_eq!(body["details"], json!({"takenBy": "service"}));

        let elsewhere = "/projects/atelier/services";
        let (status, _) = platform.post("lea", elsewhere, small("commandes-db")).await;
        assert_eq!(status, StatusCode::CREATED);
    })
    .await;
}

#[tokio::test]
async fn the_role_and_the_team_are_checked() {
    with_boutique(async |platform| {
        let (status, _) = platform.post("paul", SERVICES, small("a-db")).await;
        assert_eq!(status, StatusCode::FORBIDDEN);

        let (_, missing) = platform.get("samira", "/projects/nowhere/services").await;
        for path in [
            SERVICES,
            "/projects/boutique/services/a-db",
            "/projects/No!/services",
        ] {
            let hidden = platform.get("samira", path).await;
            assert_eq!(hidden, (StatusCode::NOT_FOUND, missing.clone()), "{path}");
        }
        let hidden = platform.post("samira", SERVICES, small("a-db")).await;
        assert_eq!(hidden, (StatusCode::NOT_FOUND, missing));
        let nowhere = "/projects/nowhere/services";
        let (status, _) = platform.post("samira", nowhere, small("a-db")).await;
        assert_eq!(status, StatusCode::NOT_FOUND);

        let entries = service_entries(&platform).await;
        assert_eq!(entries.len(), 2);
        assert!(
            entries
                .iter()
                .all(|entry| entry["error"]["code"] == "forbidden")
        );
        assert_eq!(platform.cluster.postgreses(), 0);
        let (status, _) = platform.get("lea", &format!("{SERVICES}/a-db")).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    })
    .await;
}

#[tokio::test]
async fn only_the_infra_team_sees_the_services_of_every_project() {
    with_boutique(async |platform| {
        add_project(&platform, "samira", "donnees", "Analyses").await;
        platform.post("lea", SERVICES, small("b-db")).await;
        platform.post("lea", SERVICES, small("a-db")).await;
        platform
            .post("samira", "/projects/analyses/services", small("z-db"))
            .await;
        let spec =
            json!({"version": "18", "resources": {"cpu": "1", "memory": "1Gi", "storage": "1Gi"}});
        platform.cluster.add_namespace("elsewhere", json!({}));
        platform.cluster.add_postgres("elsewhere", "not-ours", spec);

        let (_, listed) = platform.get("marc", "/services").await;
        let names = listed["items"].as_array().unwrap().iter();
        let names = names.map(|it| format!("{}/{}", it["project"], it["name"]).replace('"', ""));
        assert_eq!(
            names.collect::<Vec<_>>(),
            ["analyses/z-db", "boutique/a-db", "boutique/b-db"]
        );
        for who in ["karim", "samira"] {
            assert_eq!(
                platform.get(who, "/services").await.0,
                StatusCode::FORBIDDEN
            );
        }
    })
    .await;
}

#[tokio::test]
async fn a_silent_kubernetes_is_never_an_empty_list() {
    with_boutique(async |platform| {
        platform.cluster.fail(Failure::Down);
        for (who, path) in [
            ("lea", SERVICES),
            ("lea", "/projects/boutique/services/a"),
            ("marc", "/services"),
        ] {
            let (status, body) = platform.get(who, path).await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{path}");
            assert_eq!(body["code"], "unavailable");
        }
        let (status, _) = platform.post("lea", SERVICES, small("a-db")).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        let entries = service_entries(&platform).await;
        assert_eq!(entries[0]["outcome"], "failed");
        assert_eq!(entries[0]["error"]["code"], "unavailable");
        assert_eq!(platform.pending().await, 0);
    })
    .await;
}

#[tokio::test]
async fn a_namespace_that_was_replaced_is_not_used() {
    with_boutique(async |platform| {
        platform.cluster.remove_namespace("boutique");
        platform
            .cluster
            .add_namespace("boutique", json!({"calada.cloud/project": "other"}));
        for (status, _) in [
            platform.get("lea", SERVICES).await,
            platform.post("lea", SERVICES, small("a-db")).await,
        ] {
            assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        }
        assert_eq!(platform.cluster.postgreses(), 0);
    })
    .await;
}

#[tokio::test]
async fn a_lost_answer_keeps_its_share_of_the_quota_until_it_is_settled() {
    with_boutique(async |platform| {
        // Listing must work while the creation is lost, so the row is written by hand.
        let sql = "INSERT INTO provisioning.pending_creations
                       (id, action, team_id, project_id, project_name, service_kind, service_name,
                        cpu_millicores, memory_mib, storage_mib, actor_id, actor_name)
                   VALUES (gen_random_uuid(), 'service.create', 'produit-web', 'boutique', 'Boutique',
                           'database', 'lost-db', 15000, 1024, 1024, 'lea', 'Léa Martin')";
        sqlx::query(sql).execute(&platform.pool).await.unwrap();

        let (_, body) = platform.post("lea", SERVICES, small("a-db")).await;
        assert_eq!(body["details"]["quota"]["used"]["cpu"], "15");
        let (_, body) = platform.post("lea", SERVICES, small("lost-db")).await;
        assert_eq!(body["code"], "name_taken");

        platform.two_minutes_pass().await;
        platform.usecase.settle_abandoned_creations().await.unwrap();
        let last = service_entries(&platform).await.pop().unwrap();
        assert_eq!((&last["service"], &last["outcome"]), (&json!("lost-db"), &json!("failed")));
        let (status, _) = platform.post("lea", SERVICES, small("a-db")).await;
        assert_eq!(status, StatusCode::CREATED);
    })
    .await;
}

#[tokio::test]
async fn a_creation_that_outlives_the_api_is_settled_as_allowed() {
    with_boutique(async |platform| {
        platform.post("lea", SERVICES, small("a-db")).await;
        let id = platform.cluster.postgres("boutique", "a-db").unwrap();
        let id = id["metadata"]["annotations"]["calada.cloud/creation"]
            .as_str()
            .unwrap()
            .to_owned();
        // As if the API had stopped before settling: the same creation is pending again.
        for sql in [
            "ALTER TABLE audit.entries DISABLE TRIGGER USER".to_owned(),
            format!("DELETE FROM audit.entries WHERE id = '{id}'"),
            format!(
                "INSERT INTO provisioning.pending_creations
                     (id, action, team_id, project_id, project_name, service_kind, service_name,
                      cpu_millicores, memory_mib, storage_mib, actor_id, actor_name)
                 VALUES ('{id}', 'service.create', 'produit-web', 'boutique', 'Boutique',
                         'database', 'a-db', 2000, 4096, 51200, 'lea', 'Léa Martin')"
            ),
        ] {
            sqlx::query(&sql).execute(&platform.pool).await.unwrap();
        }
        let (_, body) = platform
            .post("lea", SERVICES, database("b-db", "15", "1Gi", "1Gi"))
            .await;
        assert_eq!(
            body["details"]["quota"]["used"]["cpu"], "2",
            "counted twice"
        );

        platform.two_minutes_pass().await;
        platform.usecase.settle_abandoned_creations().await.unwrap();
        let last = service_entries(&platform).await.pop().unwrap();
        assert_eq!(
            (&last["service"], &last["outcome"]),
            (&json!("a-db"), &json!("allowed"))
        );
        assert_eq!(platform.pending().await, 0);
    })
    .await;
}

#[tokio::test]
async fn a_malformed_database_names_every_field_to_correct() {
    with_boutique(async |platform| {
        let mut wrong = database("Commandes", "0", "4G", "50Gi");
        wrong["version"] = json!("16");
        wrong["copies"] = json!(6);
        wrong["backupSettings"] = json!({"schedule": "daily", "retentionDays": 0});
        wrong["retainDays"] = json!(91);
        wrong["restoreFrom"] = json!({"name": "A-db"});
        let mut unknown = small("a-db");
        unknown["access"] = json!([]);
        let mut nested = small("a-db");
        nested["resources"]["gpu"] = json!("1");
        let mut kind = small("a-db");
        kind["kind"] = json!("cache");
        let mut null = small("a-db");
        null["copies"] = Value::Null;
        for (body, paths) in [
            (
                wrong,
                vec![
                    "/restoreFrom/name",
                    "/name",
                    "/version",
                    "/resources/cpu",
                    "/resources/memory",
                    "/copies",
                    "/backupSettings/schedule",
                    "/backupSettings/retentionDays",
                    "/retainDays",
                ],
            ),
            (unknown, vec!["/access"]),
            (nested, vec!["/resources/gpu"]),
            (kind, vec!["/kind"]),
            (null, vec!["/copies"]),
        ] {
            let (status, answer) = platform.post("lea", SERVICES, body).await;
            assert_eq!(status, StatusCode::BAD_REQUEST);
            let fields = answer["details"]["fields"].as_array().unwrap().iter();
            let found = fields.map(|field| field["path"].as_str().unwrap());
            assert_eq!(found.collect::<Vec<_>>(), paths);
        }
        assert!(service_entries(&platform).await.is_empty());
    })
    .await;
}
