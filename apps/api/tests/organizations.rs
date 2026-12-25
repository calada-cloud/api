#![allow(clippy::unwrap_used)]

mod support;

use axum::http::StatusCode;
use serde_json::{Value, json};
use support::{Platform, import, teams, with_platform};

fn organization(id: &str, name: &str, role: Value) -> Value {
    json!({"id": id, "name": name, "role": role})
}

async fn organizations(platform: &Platform, who: &str) -> Value {
    let (status, body) = platform.get(who, "/organizations").await;
    assert_eq!(status, StatusCode::OK);
    body
}

#[tokio::test]
async fn a_team_member_is_a_member_of_the_organization() {
    with_platform(async |platform| {
        let exemple = organization("exemple", "Exemple", json!("member"));
        assert_eq!(
            organizations(&platform, "lea").await,
            json!({"items": [exemple]})
        );
    })
    .await;
}

#[tokio::test]
async fn an_owner_named_by_the_file_stays_an_owner() {
    with_platform(async |platform| {
        let mut file = teams();
        file[0]["members"] = json!([{"id": "karim", "name": "Karim Haddad", "role": "owner"}]);
        let exemple = organization("exemple", "Exemple", json!("owner"));
        let expected = json!({"items": [exemple]});

        for file in [file.clone(), file, teams()] {
            import(&platform.pool, file).await;
            assert_eq!(organizations(&platform, "karim").await, expected);
        }
    })
    .await;
}

#[tokio::test]
async fn the_infra_team_sees_every_organization_sorted_by_name() {
    with_platform(async |platform| {
        let mut file = teams();
        file.as_array_mut()
            .unwrap()
            .push(json!({"id": "labo", "name": "Écologie", "teams": []}));
        import(&platform.pool, file).await;

        let labo = organization("labo", "Écologie", Value::Null);
        let exemple = organization("exemple", "Exemple", Value::Null);
        assert_eq!(
            organizations(&platform, "marc").await,
            json!({"items": [labo, exemple]})
        );
    })
    .await;
}

#[tokio::test]
async fn someone_who_is_in_no_organization_sees_none() {
    with_platform(async |platform| {
        assert_eq!(organizations(&platform, "tom").await, json!({"items": []}));
    })
    .await;
}

#[tokio::test]
async fn nobody_lists_organizations_without_a_token() {
    with_platform(async |platform| {
        let (status, body) = platform.get_without_token("/organizations").await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(body["code"], "unauthenticated");
    })
    .await;
}

#[tokio::test]
async fn the_migration_makes_every_team_member_a_member_of_the_organization() {
    with_platform(async |platform| {
        for sql in [
            include_str!("../../../migrations/20261225000009_organization_members.down.sql"),
            include_str!("../../../migrations/20261225000009_organization_members.up.sql"),
        ] {
            sqlx::raw_sql(sql).execute(&platform.pool).await.unwrap();
        }
        let counts = "SELECT concat_ws(' ', count(*), count(o.person_id))
            FROM directory.members m
            JOIN directory.teams t ON t.id = m.team_id
            LEFT JOIN directory.organization_members o ON o.organization_id = t.organization_id
                AND o.person_id = m.person_id AND o.role = 'member'";
        assert_eq!(platform.text(counts).await, "4 4");
    })
    .await;
}
