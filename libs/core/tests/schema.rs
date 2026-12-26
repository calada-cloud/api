#![allow(clippy::unwrap_used)]

use calada_core::{domain::audit::reading::ACTIONS, infrastructure::postgres};
use sqlx::{PgConnection, PgPool, Postgres, Transaction, postgres::PgQueryResult};
use uuid::Uuid;

async fn database() -> Option<PgPool> {
    match std::env::var("DATABASE_URL") {
        Ok(url) => Some(postgres::connect(&url, 2).await.unwrap()),
        Err(_) if std::env::var("REQUIRE_DATABASE_URL").as_deref() == Ok("1") => {
            panic!("DATABASE_URL is required when REQUIRE_DATABASE_URL=1")
        }
        Err(_) => {
            eprintln!("skipped: DATABASE_URL is unset");
            None
        }
    }
}

async fn run(connection: &mut PgConnection, sql: &str) -> Result<PgQueryResult, String> {
    sqlx::query(sql)
        .execute(connection)
        .await
        .map_err(|error| error.to_string())
}

async fn with_a_team(pool: &PgPool) -> Transaction<'_, Postgres> {
    let mut tx = pool.begin().await.unwrap();
    for sql in [
        "INSERT INTO directory.organizations (id, name) VALUES ('test-org', 'Test')",
        "INSERT INTO directory.teams (id, organization_id, name) VALUES ('test-team', 'test-org', 'Test')",
    ] {
        run(&mut tx, sql).await.unwrap();
    }
    tx
}

fn pending(action: &str, project: &str, kind: &str, service: &str) -> String {
    format!(
        "INSERT INTO provisioning.pending_creations
             (id, action, team_id, project_id, project_name, service_kind, service_name, actor_id, actor_name)
         VALUES ('{}', '{action}', 'test-team', '{project}', 'Test', {kind}, {service}, 'lea', 'Léa')",
        Uuid::now_v7()
    )
}

fn allowed_entry(at: &str) -> String {
    format!(
        "INSERT INTO audit.entries (id, at, actor_id, actor_name, action, outcome)
         VALUES ('{}', {at}, 'lea', 'Léa', 'project.create', 'allowed')",
        Uuid::now_v7()
    )
}

#[tokio::test]
async fn an_audit_entry_can_neither_change_nor_disappear() {
    let Some(pool) = database().await else {
        return;
    };
    for (at, change) in [
        ("now()", "UPDATE audit.entries SET actor_name = 'Tom'"),
        ("now()", "TRUNCATE audit.entries"),
        ("now()", "DELETE FROM audit.entries"),
        (
            "now() - INTERVAL '364 days'",
            "DELETE FROM audit.entries WHERE at < now() - INTERVAL '363 days'",
        ),
        (
            "now() - INTERVAL '2 years'",
            "UPDATE audit.entries SET actor_name = 'Tom'",
        ),
    ] {
        let mut tx = pool.begin().await.unwrap();
        run(&mut tx, &allowed_entry(at)).await.unwrap();
        let refusal = run(&mut tx, change).await.unwrap_err();
        assert!(
            refusal.contains("never change"),
            "{at}, {change}: {refusal}"
        );
    }
}

#[tokio::test]
async fn an_audit_entry_can_be_erased_after_one_year() {
    let Some(pool) = database().await else {
        return;
    };
    let mut tx = pool.begin().await.unwrap();
    run(&mut tx, &allowed_entry("now() - INTERVAL '367 days'"))
        .await
        .unwrap();
    let erased = run(
        &mut tx,
        "DELETE FROM audit.entries WHERE at < now() - INTERVAL '1 year'",
    )
    .await
    .unwrap();
    assert!(erased.rows_affected() >= 1);
}

#[tokio::test]
async fn an_audit_entry_has_one_of_the_actions_of_the_contract() {
    let Some(pool) = database().await else {
        return;
    };
    assert_eq!(ACTIONS.len(), 20);
    let mut tx = pool.begin().await.unwrap();
    let entry = |action: &str| {
        format!(
            "INSERT INTO audit.entries (id, actor_id, actor_name, action, outcome)
             VALUES ('{}', 'lea', 'Léa', '{action}', 'allowed')",
            Uuid::now_v7()
        )
    };
    for action in ACTIONS {
        run(&mut tx, &entry(action)).await.unwrap();
    }
    let refusal = run(&mut tx, &entry("team.rename")).await.unwrap_err();
    assert!(refusal.contains("entries_action_check"), "{refusal}");
}

#[tokio::test]
async fn an_audit_entry_has_an_error_unless_it_was_allowed() {
    let Some(pool) = database().await else {
        return;
    };
    for (outcome, error) in [
        ("allowed", r#"'{"code": "forbidden"}'"#),
        ("refused", "NULL"),
        ("failed", "NULL"),
    ] {
        let mut tx = pool.begin().await.unwrap();
        let entry = format!(
            "INSERT INTO audit.entries (id, actor_id, actor_name, action, outcome, error)
             VALUES ('{}', 'lea', 'Léa', 'project.create', '{outcome}', {error})",
            Uuid::now_v7()
        );
        assert!(run(&mut tx, &entry).await.is_err(), "{outcome}");
    }
}

#[tokio::test]
async fn one_name_has_at_most_one_pending_creation() {
    let Some(pool) = database().await else {
        return;
    };
    for (action, kind, service) in [
        ("project.create", "NULL", "NULL"),
        ("service.create", "'database'", "'orders-db'"),
        ("service.restore", "'database'", "'orders-db'"),
    ] {
        let mut tx = with_a_team(&pool).await;
        let creation = || pending(action, "boutique", kind, service);
        run(&mut tx, &creation()).await.unwrap();
        let refusal = run(&mut tx, &creation()).await.unwrap_err();
        assert!(refusal.contains("project_id_service_name"), "{refusal}");
    }
}

#[tokio::test]
async fn a_pending_creation_names_a_service_only_when_it_creates_one() {
    let Some(pool) = database().await else {
        return;
    };
    for sql in [
        pending("project.create", "boutique", "'database'", "'orders-db'"),
        pending("service.create", "boutique", "NULL", "NULL"),
        pending("service.create", "boutique", "'database'", "NULL"),
        pending("service.restore", "boutique", "NULL", "NULL"),
    ] {
        let mut tx = with_a_team(&pool).await;
        assert!(run(&mut tx, &sql).await.is_err(), "{sql}");
    }
}

#[tokio::test]
async fn a_project_identifier_is_a_valid_namespace_name() {
    let Some(pool) = database().await else {
        return;
    };
    let too_long = "a".repeat(64);
    let longest = "a".repeat(63);
    for (id, valid) in [
        ("boutique-ete", true),
        ("a", true),
        (longest.as_str(), true),
        (too_long.as_str(), false),
        ("", false),
        ("Boutique", false),
        ("-boutique", false),
        ("boutique-", false),
        ("boutique.ete", false),
        ("boutique\n", false),
    ] {
        let mut tx = with_a_team(&pool).await;
        let project = format!(
            "INSERT INTO directory.projects (id, uid, team_id, name)
             VALUES ('{id}', '{}', 'test-team', 'Test')",
            Uuid::now_v7()
        );
        assert_eq!(run(&mut tx, &project).await.is_ok(), valid, "{id:?}");
    }
}
