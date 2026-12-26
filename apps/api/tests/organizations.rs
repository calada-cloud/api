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

fn person(id: &str, name: &str) -> Value {
    json!({"id": id, "name": name})
}

fn member(id: &str, name: &str, role: &str) -> Value {
    json!({"person": person(id, name), "role": role})
}

fn with_another_organization() -> Value {
    let mut file = teams();
    file.as_array_mut()
        .unwrap()
        .push(json!({"id": "labo", "name": "Labo", "teams": [{
            "id": "recherche", "name": "Recherche",
            "members": [{"id": "tom", "name": "Tom Nguyen", "role": "owner"}],
            "quota": {"cpu": "1", "memory": "1Gi", "storage": "1Gi"},
        }]}));
    file
}

#[tokio::test]
async fn a_member_gets_the_members_of_the_organization_and_their_own_role() {
    with_platform(async |platform| {
        let mut file = teams();
        file[0]["members"] = json!([{"id": "karim", "name": "Karim Haddad", "role": "owner"}]);
        import(&platform.pool, file).await;

        let (status, body) = platform.get("lea", "/organizations/exemple").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            json!({"id": "exemple", "name": "Exemple", "role": "member", "members": [
                member("karim", "Karim Haddad", "owner"),
                member("lea", "Léa Martin", "member"),
                member("paul", "Paul Girard", "member"),
                member("samira", "Samira Benali", "member"),
            ]})
        );
    })
    .await;
}

#[tokio::test]
async fn the_infra_team_gets_an_organization_without_a_role_and_another_organization_gets_nothing()
{
    with_platform(async |platform| {
        import(&platform.pool, with_another_organization()).await;

        let (status, body) = platform.get("marc", "/organizations/exemple").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["role"], Value::Null);

        for path in ["/organizations/exemple", "/organizations/exemple/teams"] {
            let (status, body) = platform.get("tom", path).await;
            assert_eq!(status, StatusCode::NOT_FOUND);
            assert_eq!(body["code"], "not_found");
        }
    })
    .await;
}

#[tokio::test]
async fn a_member_sees_every_team_of_the_organization_with_its_projects_and_members() {
    with_platform(async |platform| {
        import(&platform.pool, with_another_organization()).await;
        let project = json!({"team": "produit-web", "name": "Boutique"});
        let (status, _) = platform.post("karim", "/projects", project).await;
        assert_eq!(status, StatusCode::CREATED);
        platform.get_as("karim", "Karim Haddad", "/session").await;

        let (status, body) = platform.get("lea", "/organizations/exemple/teams").await;
        assert_eq!(status, StatusCode::OK);
        let exemple = json!({"id": "exemple", "name": "Exemple"});
        assert_eq!(
            body,
            json!({"items": [
                {
                    "id": "donnees", "name": "Données", "organization": exemple,
                    "projects": [],
                    "members": [member("samira", "Samira Benali", "owner")],
                },
                {
                    "id": "produit-web", "name": "Produit web", "organization": exemple,
                    "projects": [{"id": "boutique", "name": "Boutique"}],
                    "members": [
                        member("karim", "Karim Haddad", "owner"),
                        member("lea", "Léa Martin", "developer"),
                        member("paul", "Paul Girard", "viewer"),
                    ],
                },
            ]})
        );
        let (_, projects) = platform.get("lea", "/projects").await;
        assert_eq!(projects["items"].as_array().unwrap().len(), 1);
        let (_, projects) = platform
            .get_as("samira", "Samira Benali", "/projects")
            .await;
        assert_eq!(projects["items"], json!([]));
    })
    .await;
}

#[tokio::test]
async fn an_unknown_organization_is_not_found() {
    with_platform(async |platform| {
        for who in ["marc", "lea"] {
            for path in [
                "/organizations/nothing",
                "/organizations/nothing/teams",
                "/organizations/No_Such",
                "/organizations/No_Such/teams",
            ] {
                let (status, body) = platform.get(who, path).await;
                assert_eq!(status, StatusCode::NOT_FOUND, "{who} {path}");
                assert_eq!(body["code"], "not_found");
            }
        }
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
