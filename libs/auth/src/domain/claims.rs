use calada_core::domain::person::{Person, PersonId};
use serde::Deserialize;
use serde_json::Value;

use super::errors::AuthError;

const ACCESS_TOKEN: &str = "Bearer";

#[derive(Debug, Clone, Deserialize)]
pub struct Claims {
    pub sub: String,
    pub typ: Option<String>,
    pub cnf: Option<Value>,
    pub given_name: Option<String>,
    pub family_name: Option<String>,
    pub preferred_username: Option<String>,
}

impl TryFrom<Claims> for Person {
    type Error = AuthError;

    fn try_from(claims: Claims) -> Result<Self, Self::Error> {
        // FerrisKey signs access, refresh and ID tokens with the same key.
        if claims.typ.as_deref() != Some(ACCESS_TOKEN) {
            return Err(AuthError::Rejected(format!(
                "not an access token: typ is {:?}",
                claims.typ
            )));
        }
        if claims.cnf.is_some() {
            return Err(AuthError::Rejected(
                "bound to a client certificate that is not verified here".into(),
            ));
        }
        let name = full_name(&claims).unwrap_or_else(|| claims.sub.clone());
        let id = PersonId::try_from(claims.sub)
            .map_err(|error| AuthError::Rejected(error.to_string()))?;
        Ok(Self { id, name })
    }
}

fn full_name(claims: &Claims) -> Option<String> {
    let names = [&claims.given_name, &claims.family_name];
    let full = names
        .into_iter()
        .flatten()
        .map(|name| name.trim())
        .filter(|name| !name.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let username = || claims.preferred_username.as_deref().map(str::trim);
    Some(full).filter(|name| !name.is_empty()).or_else(|| {
        username()
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn person(extra: Value) -> Result<Person, AuthError> {
        let mut claims = json!({"sub": "id-1", "typ": "Bearer"});
        for (name, value) in extra.as_object().unwrap() {
            claims[name] = value.clone();
        }
        Person::try_from(serde_json::from_value::<Claims>(claims).unwrap())
    }

    #[test]
    fn the_name_falls_back_to_the_username_then_to_the_id() {
        for (claims, expected) in [
            (
                json!({"given_name": "Léa", "family_name": "Martin", "preferred_username": "lea"}),
                "Léa Martin",
            ),
            (json!({"given_name": "", "family_name": "Martin"}), "Martin"),
            (
                json!({"given_name": " ", "preferred_username": "lea"}),
                "lea",
            ),
            (json!({"preferred_username": ""}), "id-1"),
        ] {
            assert_eq!(person(claims).unwrap().name, expected);
        }
    }

    #[test]
    fn only_an_unbound_access_token_names_a_person() {
        for claims in [
            json!({"typ": "Refresh"}),
            json!({"typ": "ID"}),
            json!({"typ": "Temporary"}),
            json!({"typ": null}),
            json!({"sub": ""}),
            json!({"cnf": {"x5t#S256": "abc"}}),
        ] {
            assert!(
                matches!(person(claims.clone()), Err(AuthError::Rejected(_))),
                "{claims}"
            );
        }
    }
}
