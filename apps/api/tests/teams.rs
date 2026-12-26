#![allow(clippy::unwrap_used)]

mod support;

use axum::http::StatusCode;
use serde_json::{Value, json};
use support::{Platform, import, teams, with_platform};

fn ids(body: &Value) -> Vec<&str> {
    let items = body["items"].as_array().unwrap();
    items
        .iter()
        .map(|item| item["id"].as_str().unwrap())
        .collect()
}

async fn search(platform: &Platform, query: &str) -> Value {
    let path = format!("/people?search={query}");
    let (status, body) = platform.get_as("karim", "Karim Haddad", &path).await;
    assert_eq!(status, StatusCode::OK);
    body
}

#[tokio::test]
async fn only_the_infra_team_lists_every_team_sorted_by_name() {
    with_platform(async |platform| {
        let (status, body) = platform.get("karim", "/teams").await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(body["code"], "forbidden");

        let (status, body) = platform.get("marc", "/teams").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(ids(&body), ["donnees", "produit-web"]);
        assert_eq!(body["items"][0]["members"][0]["person"]["id"], "samira");
    })
    .await;
}

#[tokio::test]
async fn a_team_is_seen_by_its_members_and_by_the_owners_of_its_organization() {
    with_platform(async |platform| {
        let mut file = teams();
        file[0]["members"] = json!([{"id": "nadia", "name": "Nadia Roux", "role": "owner"}]);
        import(&platform.pool, file).await;

        for who in ["paul", "nadia", "marc"] {
            let (status, body) = platform.get(who, "/teams/produit-web").await;
            assert_eq!(status, StatusCode::OK, "{who}");
            assert_eq!(body["projects"], json!([]));
            assert_eq!(body["members"].as_array().unwrap().len(), 3);
        }
        let (status, body) = platform.get("samira", "/teams/produit-web").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body["code"], "not_found");

        let project = json!({"team": "produit-web", "name": "Boutique"});
        let (status, _) = platform.post("karim", "/projects", project).await;
        assert_eq!(status, StatusCode::CREATED);
        let (_, body) = platform.get("paul", "/teams/produit-web").await;
        assert_eq!(
            body["projects"],
            json!([{"id": "boutique", "name": "Boutique"}])
        );
    })
    .await;
}

#[tokio::test]
async fn an_unknown_team_is_not_found() {
    with_platform(async |platform| {
        for path in ["/teams/nothing", "/teams/No_Such"] {
            let (status, body) = platform.get("marc", path).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
            assert_eq!(body["code"], "not_found");
        }
    })
    .await;
}

#[tokio::test]
async fn a_person_is_found_once_they_have_signed_in() {
    with_platform(async |platform| {
        assert_eq!(search(&platform, "lea").await, json!({"items": []}));

        platform.get("lea", "/session").await;
        assert_eq!(
            search(&platform, "lea").await,
            json!({"items": [{"id": "lea", "name": "Léa Martin"}]})
        );
        assert_eq!(search(&platform, "paul").await, json!({"items": []}));

        let (status, body) = platform.get_as("karim", "Karim Haddad", "/people").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(ids(&body), ["karim", "lea"]);
    })
    .await;
}

#[tokio::test]
async fn the_first_sign_in_is_kept() {
    with_platform(async |platform| {
        let signed_in =
            "SELECT coalesce(max(signed_in_at)::text, '') FROM directory.people WHERE id = 'lea'";
        assert_eq!(platform.text(signed_in).await, "");

        platform.get("lea", "/session").await;
        let first = platform.text(signed_in).await;
        assert_ne!(first, "");

        platform.get_as("lea", "Léa Durand", "/session").await;
        import(&platform.pool, teams()).await;
        assert_eq!(platform.text(signed_in).await, first);
    })
    .await;
}

#[tokio::test]
async fn only_the_owners_of_a_team_or_an_organization_find_people() {
    with_platform(async |platform| {
        for who in ["lea", "paul", "tom"] {
            let (status, body) = platform.get(who, "/people").await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{who}");
            assert_eq!(body["code"], "forbidden");
        }
        let mut file = teams();
        file[0]["members"] = json!([{"id": "nadia", "name": "Nadia Roux", "role": "owner"}]);
        import(&platform.pool, file).await;
        for who in ["samira", "nadia", "marc"] {
            let (status, _) = platform.get(who, "/people").await;
            assert_eq!(status, StatusCode::OK, "{who}");
        }
    })
    .await;
}

#[tokio::test]
async fn a_search_that_the_contract_refuses_is_refused() {
    with_platform(async |platform| {
        let longest = "%C3%A9".repeat(100);
        assert_eq!(search(&platform, &longest).await, json!({"items": []}));

        for query in [
            format!("search={}", "a".repeat(101)),
            "search=%00".to_owned(),
            "search=a&search=b".to_owned(),
            "serach=a".to_owned(),
        ] {
            let path = format!("/people?{query}");
            let (status, body) = platform.get("karim", &path).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{query}");
            assert_eq!(body["code"], "invalid_request");
        }
    })
    .await;
}

#[tokio::test]
async fn the_search_ignores_case_and_accents() {
    with_platform(async |platform| {
        platform.get("lea", "/session").await;
        for query in ["LEA", "l%C3%A9a", "L%C3%89A%20MAR", "martin"] {
            assert_eq!(ids(&search(&platform, query).await), ["lea"], "{query}");
        }
    })
    .await;
}

#[tokio::test]
async fn the_first_fifty_people_are_given_sorted_by_name() {
    with_platform(async |platform| {
        sqlx::query(
            "INSERT INTO directory.people (id, name, signed_in_at)
             SELECT 'person-' || number, 'Zoé ' || lpad(number::text, 2, '0'), now()
             FROM generate_series(1, 60) AS number",
        )
        .execute(&platform.pool)
        .await
        .unwrap();

        let body = search(&platform, "zoe").await;
        let found = ids(&body);
        assert_eq!(found.len(), 50);
        assert_eq!((found[0], found[49]), ("person-1", "person-50"));
    })
    .await;
}
