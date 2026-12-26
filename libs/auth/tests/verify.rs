#![allow(clippy::unwrap_used)]

use std::time::Duration;

use calada_auth::{
    AuthError, Authorities, FerrisKeyVerifier, InvalidAuthorities, KeyRefresh, TokenVerifier,
    testing::{AUDIENCE, FakeIssuer, SigningKey, now},
};
use jsonwebtoken::{Algorithm, EncodingKey, Header};
use serde_json::{Value, json};

const NO_PAUSE: KeyRefresh = KeyRefresh {
    maximum_age: Duration::from_secs(600),
    pause_after_success: Duration::ZERO,
    pause_after_failure: Duration::ZERO,
};

fn verifier(issuer: &FakeIssuer, refresh: KeyRefresh) -> FerrisKeyVerifier {
    FerrisKeyVerifier::new(issuer.issuer(), AUDIENCE, &Authorities::default(), refresh).unwrap()
}

fn is_rejected<T>(result: &Result<T, AuthError>) -> bool {
    matches!(result, Err(AuthError::Rejected(_)))
}

#[tokio::test]
async fn a_valid_access_token_names_its_person() {
    let issuer = FakeIssuer::start().await;
    let verifier = verifier(&issuer, KeyRefresh::default());
    let person = verifier.verify(&issuer.token("id-1")).await.unwrap();
    assert_eq!(person.id.as_str(), "id-1");
    assert_eq!(person.name, "Léa Martin");
}

#[tokio::test]
async fn wrong_claims_are_rejected() {
    let issuer = FakeIssuer::start().await;
    let verifier = verifier(&issuer, KeyRefresh::default());
    let cases: [(&str, Value); 12] = [
        ("exp", json!(now() - 3600)),
        ("exp", Value::Null),
        ("nbf", json!(now() + 3600)),
        ("iss", json!("https://elsewhere.example.org/realms/calada")),
        ("iss", Value::Null),
        ("aud", json!(["calada-realm", "account"])),
        ("aud", json!("calada-api-2")),
        ("aud", Value::Null),
        ("sub", Value::Null),
        ("typ", json!("Refresh")),
        ("typ", json!("ID")),
        ("typ", Value::Null),
    ];
    for (claim, value) in cases {
        let mut claims = issuer.claims("id-1");
        if value.is_null() {
            claims.as_object_mut().unwrap().remove(claim);
        } else {
            claims[claim] = value.clone();
        }
        let result = verifier.verify(&issuer.key.sign(&claims)).await;
        assert!(is_rejected(&result), "{claim} = {value}: {result:?}");
    }
}

#[tokio::test]
async fn wrong_signatures_are_rejected() {
    let issuer = FakeIssuer::start().await;
    let verifier = verifier(&issuer, KeyRefresh::default());
    let claims = issuer.claims("id-1");

    let forged = SigningKey::generate(&issuer.key.kid).sign(&claims);
    let other_algorithm = issuer.key.sign_with(Algorithm::RS512, &claims);

    let mut header = Header::new(Algorithm::HS256);
    header.kid = Some(issuer.key.kid.clone());
    let secret = EncodingKey::from_secret(b"public");
    let symmetric = jsonwebtoken::encode(&header, &claims, &secret).unwrap();

    let valid = issuer.token("id-1");
    let (signed, _) = valid.rsplit_once('.').unwrap();
    let (_, signature) = valid.rsplit_once('.').unwrap();
    let other = issuer.token("id-2");
    let (other_signed, _) = other.rsplit_once('.').unwrap();

    for (case, token) in [
        ("another key with the same kid", forged),
        ("RS512", other_algorithm),
        ("HS256", symmetric),
        ("no signature", format!("{signed}.")),
        (
            "payload of another token",
            format!("{other_signed}.{signature}"),
        ),
        ("not a token", "abc".to_owned()),
    ] {
        let result = verifier.verify(&token).await;
        assert!(is_rejected(&result), "{case}: {result:?}");
    }
}

#[tokio::test]
async fn a_new_signing_key_is_picked_up_and_a_removed_one_is_refused() {
    let issuer = FakeIssuer::start().await;
    let refresh = KeyRefresh {
        maximum_age: Duration::ZERO,
        ..NO_PAUSE
    };
    let verifier = verifier(&issuer, refresh);
    let old = issuer.token("id-1");
    verifier.verify(&old).await.unwrap();

    let next = SigningKey::generate("key-2");
    issuer.serve_only(&[&next]);
    let new = next.sign(&issuer.claims("id-1"));
    verifier.verify(&new).await.unwrap();
    assert!(is_rejected(&verifier.verify(&old).await));
}

#[tokio::test]
async fn unknown_signing_keys_do_not_flood_the_issuer() {
    let issuer = FakeIssuer::start().await;
    let verifier = verifier(&issuer, KeyRefresh::default());
    let unknown = SigningKey::generate("unknown").sign(&issuer.claims("id-1"));
    for _ in 0..20 {
        assert!(is_rejected(&verifier.verify(&unknown).await));
    }
    assert_eq!(issuer.fetches(), 1);
}

#[tokio::test]
async fn an_issuer_that_is_down_is_unavailable_until_it_comes_back() {
    let issuer = FakeIssuer::start().await;
    let verifier = verifier(&issuer, NO_PAUSE);
    let token = issuer.token("id-1");

    issuer.set_down(true);
    let result = verifier.verify(&token).await;
    assert!(
        matches!(result, Err(AuthError::Unavailable(_))),
        "{result:?}"
    );

    issuer.set_down(false);
    verifier.verify(&token).await.unwrap();
}

#[tokio::test]
async fn known_keys_still_work_while_the_issuer_is_down() {
    let issuer = FakeIssuer::start().await;
    let refresh = KeyRefresh {
        maximum_age: Duration::ZERO,
        ..NO_PAUSE
    };
    let verifier = verifier(&issuer, refresh);
    let token = issuer.token("id-1");
    verifier.verify(&token).await.unwrap();
    issuer.set_down(true);
    verifier.verify(&token).await.unwrap();
}

#[tokio::test]
async fn an_issuer_that_announces_another_name_is_not_trusted() {
    let issuer = FakeIssuer::start().await;
    let alias = issuer.issuer().replace("127.0.0.1", "localhost");
    let verifier =
        FerrisKeyVerifier::new(&alias, AUDIENCE, &Authorities::default(), NO_PAUSE).unwrap();
    let mut claims = issuer.claims("id-1");
    claims["iss"] = json!(alias);
    let result = verifier.verify(&issuer.key.sign(&claims)).await;
    assert!(
        matches!(result, Err(AuthError::Unavailable(_))),
        "{result:?}"
    );
}

#[tokio::test]
async fn a_private_authority_is_trusted_only_when_it_is_given() {
    let (issuer, authority) = FakeIssuer::start_private().await;
    let token = issuer.token("id-1");
    let trusting = |authorities: &Authorities| {
        FerrisKeyVerifier::new(issuer.issuer(), AUDIENCE, authorities, NO_PAUSE).unwrap()
    };
    let person = trusting(&authority.parse().unwrap()).verify(&token).await;
    assert_eq!(person.unwrap().id.as_str(), "id-1");

    let (_, another) = FakeIssuer::start_private().await;
    for authorities in [Authorities::default(), another.parse().unwrap()] {
        let result = trusting(&authorities).verify(&token).await;
        assert!(matches!(result, Err(AuthError::Unavailable(_))));
    }
    let both = format!("{another}{authority}").parse().unwrap();
    assert!(trusting(&both).verify(&token).await.is_ok());
}

#[test]
fn an_authority_that_is_not_a_certificate_is_refused() {
    let read = |pem: &str| pem.parse::<Authorities>();
    assert!(matches!(
        read("/etc/ssl/authority.pem"),
        Err(InvalidAuthorities::Missing)
    ));
    let broken = "-----BEGIN CERTIFICATE-----\nY2FsYWRh\n-----END CERTIFICATE-----\n";
    assert!(matches!(
        read(broken),
        Err(InvalidAuthorities::Unreadable(_))
    ));
}
