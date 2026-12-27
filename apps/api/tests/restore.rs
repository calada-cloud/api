#![allow(clippy::unwrap_used)]

mod support;

use axum::http::StatusCode;
use serde_json::{Value, json};
use support::{Platform, with_platform};

const SERVICES: &str = "/projects/boutique/services";
const LAST_BACKUP: &str = "2026-12-24T03:00:00Z";

fn database(name: &str, cpu: &str) -> Value {
    json!({
        "kind": "database",
        "name": name,
        "version": "18",
        "resources": {"cpu": cpu, "memory": "4Gi", "storage": "50Gi"},
    })
}

fn copy_of(source: &str, at: Option<&str>) -> Value {
    let mut request = database("boutique-db-copy", "2");
    request["restoreFrom"] = match at {
        Some(at) => json!({"name": source, "at": at}),
        None => json!({"name": source}),
    };
    request
}

async fn add_project(platform: &Platform, name: &str) {
    let project = json!({"team": "produit-web", "name": name});
    let (status, _) = platform.post("karim", "/projects", project).await;
    assert_eq!(status, StatusCode::CREATED);
    platform.enlarge(&name.to_lowercase()).await;
}

fn add_source(platform: &Platform, project: &str, backed_up: &str) {
    let spec = json!({
        "version": "18",
        "resources": {"cpu": "2", "memory": "4Gi", "storage": "50Gi"},
        "access": [{"kind": "User", "name": "lea", "role": "read"}],
    });
    platform.cluster.add_postgres(project, "boutique-db", spec);
    let status = json!({
        "observedGeneration": 1,
        "conditions": [{
            "type": "BackedUp", "status": backed_up, "reason": "Any", "message": "",
            "observedGeneration": 1, "lastTransitionTime": LAST_BACKUP,
        }],
        "lastBackupAt": LAST_BACKUP,
    });
    platform.cluster.set_status(project, "boutique-db", status);
}

async fn with_source(backed_up: &str, test: impl AsyncFnOnce(Platform)) {
    with_platform(async |platform| {
        add_project(&platform, "Boutique").await;
        add_source(&platform, "boutique", backed_up);
        test(platform).await;
    })
    .await;
}

async fn entries(platform: &Platform, action: &str) -> Vec<Value> {
    let entries = platform.audit().await.into_iter();
    entries.filter(|entry| entry["action"] == action).collect()
}

async fn assert_refused(platform: &Platform, request: Value, status: StatusCode, code: &str) {
    let existing = platform.cluster.postgreses();
    let (found, body) = platform.post("lea", SERVICES, request).await;
    assert_eq!((found, &body["code"]), (status, &json!(code)), "{body}");
    assert_eq!(platform.cluster.postgreses(), existing);
    assert_eq!(platform.pending().await, 0);
}

#[tokio::test]
async fn a_restore_creates_a_copy_and_leaves_its_source_unchanged() {
    with_source("True", async |platform| {
        let source = platform.cluster.postgres("boutique", "boutique-db");
        let request = copy_of("boutique-db", Some("2026-12-24T03:30:00Z"));
        let (status, _) = platform.post("lea", SERVICES, request).await;
        assert_eq!(status, StatusCode::CREATED);

        let copy = platform
            .cluster
            .postgres("boutique", "boutique-db-copy")
            .unwrap();
        assert_eq!(
            copy["spec"]["restoreFrom"],
            json!({"name": "boutique-db", "at": "2026-12-24T03:30:00Z"})
        );
        assert_eq!(copy["spec"].get("access"), None);
        assert_eq!(platform.cluster.postgres("boutique", "boutique-db"), source);
    })
    .await;
}

#[tokio::test]
async fn a_copy_says_what_it_was_restored_from() {
    with_source("True", async |platform| {
        let request = copy_of("boutique-db", None);
        platform.post("lea", SERVICES, request).await;
        let path = format!("{SERVICES}/boutique-db-copy");
        let (_, copy) = platform.get("paul", &path).await;
        assert_eq!(
            copy["restoredFrom"],
            json!({"name": "boutique-db", "at": null})
        );
        let path = format!("{SERVICES}/boutique-db");
        let (_, source) = platform.get("paul", &path).await;
        assert_eq!(source["restoredFrom"], Value::Null);
    })
    .await;
}

#[tokio::test]
async fn the_confirmed_backup_of_a_database_is_listed() {
    with_source("True", async |platform| {
        let path = format!("{SERVICES}/boutique-db");
        let (_, source) = platform.get("paul", &path).await;
        assert_eq!(source["backups"], json!([LAST_BACKUP]));
    })
    .await;
}

#[tokio::test]
async fn a_source_without_a_backup_is_not_restored() {
    with_source("False", async |platform| {
        let request = copy_of("boutique-db", None);
        let (_, body) = platform.post("lea", SERVICES, request.clone()).await;
        assert_eq!(
            body,
            json!({
                "code": "backup_missing",
                "message": "boutique-db has no confirmed backup.",
                "status": 409,
                "details": {},
            })
        );
        assert_refused(&platform, request, StatusCode::CONFLICT, "backup_missing").await;
    })
    .await;
}

#[tokio::test]
async fn a_moment_before_the_last_backup_has_nothing_to_restore() {
    with_source("True", async |platform| {
        let request = copy_of("boutique-db", Some("2026-12-24T02:59:59Z"));
        let (_, body) = platform.post("lea", SERVICES, request.clone()).await;
        assert_eq!(
            body["message"],
            "boutique-db has no confirmed backup at or before this time."
        );
        assert_refused(&platform, request, StatusCode::CONFLICT, "backup_missing").await;
    })
    .await;
}

#[tokio::test]
async fn without_a_moment_the_last_backup_is_restored() {
    with_source("True", async |platform| {
        let request = copy_of("boutique-db", None);
        let (status, _) = platform.post("lea", SERVICES, request).await;
        assert_eq!(status, StatusCode::CREATED);
        let copy = platform
            .cluster
            .postgres("boutique", "boutique-db-copy")
            .unwrap();
        assert_eq!(copy["spec"]["restoreFrom"], json!({"name": "boutique-db"}));
    })
    .await;
}

#[tokio::test]
async fn a_source_is_a_database_of_the_same_project() {
    with_source("True", async |platform| {
        add_project(&platform, "Atelier").await;
        add_source(&platform, "atelier", "True");
        platform.cluster.add_postgres(
            "atelier",
            "atelier-db",
            json!({
                "version": "18",
                "resources": {"cpu": "1", "memory": "1Gi", "storage": "1Gi"},
            }),
        );
        for source in ["unknown-db", "atelier-db"] {
            let request = copy_of(source, None);
            assert_refused(&platform, request, StatusCode::NOT_FOUND, "not_found").await;
        }
    })
    .await;
}

#[tokio::test]
async fn a_copy_must_fit_in_the_quota() {
    with_source("True", async |platform| {
        let mut request = copy_of("boutique-db", None);
        request["resources"]["cpu"] = json!("15");
        assert_refused(&platform, request, StatusCode::CONFLICT, "quota_exceeded").await;
    })
    .await;
}

#[tokio::test]
async fn a_copy_has_the_version_of_its_source() {
    with_source("True", async |platform| {
        let mut request = copy_of("boutique-db", None);
        request["version"] = json!("17");
        let (_, body) = platform.post("lea", SERVICES, request.clone()).await;
        assert_eq!(
            body["details"]["fields"],
            json!([{
                "path": "/version",
                "problem": "A copy has the version of its source: use \"18\".",
            }])
        );
        assert_refused(
            &platform,
            request,
            StatusCode::BAD_REQUEST,
            "invalid_request",
        )
        .await;
    })
    .await;
}

#[tokio::test]
async fn a_malformed_restore_names_every_field_to_correct() {
    with_source("True", async |platform| {
        let request = copy_of("Boutique", Some("yesterday"));
        let (status, body) = platform.post("lea", SERVICES, request).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let fields = body["details"]["fields"].as_array().unwrap();
        let paths = fields.iter().map(|field| &field["path"]);
        assert_eq!(
            paths.collect::<Vec<_>>(),
            ["/restoreFrom/name", "/restoreFrom/at"]
        );
        assert_eq!(
            fields[1]["problem"],
            "Use a moment such as \"2026-12-24T03:30:00Z\"."
        );
    })
    .await;
}

#[tokio::test]
async fn an_allowed_restore_is_audited_as_a_restore() {
    with_source("True", async |platform| {
        let request = copy_of("boutique-db", Some("2026-12-24T03:30:00Z"));
        platform.post("lea", SERVICES, request).await;
        let restores = entries(&platform, "service.restore").await;
        assert_eq!(restores.len(), 1);
        assert_eq!(restores[0]["outcome"], "allowed");
        assert_eq!(restores[0]["service"], "boutique-db-copy");
        let changes = restores[0]["changes"].as_array().unwrap();
        for (path, after) in [
            ("/restoreFrom/name", "boutique-db"),
            ("/restoreFrom/at", "2026-12-24T03:30:00Z"),
        ] {
            let change = json!({"path": path, "before": null, "after": after});
            assert!(changes.contains(&change), "{changes:?}");
        }
        assert!(entries(&platform, "service.create").await.is_empty());
    })
    .await;
}

#[tokio::test]
async fn a_refused_restore_is_audited_as_a_restore() {
    with_source("False", async |platform| {
        let request = copy_of("boutique-db", None);
        platform.post("lea", SERVICES, request).await;
        let restores = entries(&platform, "service.restore").await;
        assert_eq!(restores.len(), 1);
        assert_eq!(restores[0]["outcome"], "refused");
        assert_eq!(restores[0]["error"]["code"], "backup_missing");
        assert!(entries(&platform, "service.create").await.is_empty());
    })
    .await;
}

#[tokio::test]
async fn an_abandoned_restore_is_settled_as_a_restore() {
    with_source("True", async |platform| {
        let sql = "INSERT INTO provisioning.pending_creations
                (id, action, team_id, project_id, project_name, service_kind, service_name,
                 actor_id, actor_name)
            VALUES (gen_random_uuid(), 'service.restore', 'produit-web', 'boutique', 'Boutique',
                    'database', 'lost-db', 'lea', 'Léa Martin')";
        sqlx::query(sql).execute(&platform.pool).await.unwrap();
        platform.two_minutes_pass().await;
        platform.usecase.settle_abandoned_creations().await.unwrap();
        let restores = entries(&platform, "service.restore").await;
        assert_eq!(restores.len(), 1);
        assert_eq!(restores[0]["service"], "lost-db");
        assert!(entries(&platform, "service.create").await.is_empty());
        assert_eq!(platform.pending().await, 0);
    })
    .await;
}

#[tokio::test]
async fn a_viewer_does_not_restore() {
    with_source("True", async |platform| {
        let request = copy_of("boutique-db", None);
        let (status, body) = platform.post("paul", SERVICES, request).await;
        assert_eq!(
            (status, &body["code"]),
            (StatusCode::FORBIDDEN, &json!("forbidden"))
        );
        assert_eq!(platform.cluster.postgreses(), 1);
    })
    .await;
}
