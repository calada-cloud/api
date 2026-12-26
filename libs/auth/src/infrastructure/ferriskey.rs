use std::sync::Arc;

use calada_core::domain::person::Person;
use jsonwebtoken::{Algorithm, Validation};

pub use super::keys::KeyRefresh;
use super::{authorities::Authorities, keys::SigningKeys};
use crate::domain::{claims::Claims, errors::AuthError, ports::TokenVerifier};

const LEEWAY_SECS: u64 = 30;

#[derive(Clone)]
pub struct FerrisKeyVerifier {
    keys: Arc<SigningKeys>,
    validation: Arc<Validation>,
}

impl FerrisKeyVerifier {
    pub fn new(
        issuer: &str,
        audience: &str,
        authorities: &Authorities,
        refresh: KeyRefresh,
    ) -> Result<Self, reqwest::Error> {
        let mut validation = Validation::new(Algorithm::RS256);
        validation.set_issuer(&[issuer]);
        validation.set_audience(&[audience]);
        validation.set_required_spec_claims(&["exp", "iss", "sub", "aud"]);
        validation.validate_nbf = true;
        validation.leeway = LEEWAY_SECS;
        Ok(Self {
            keys: Arc::new(SigningKeys::new(issuer, authorities, refresh)?),
            validation: Arc::new(validation),
        })
    }
}

impl TokenVerifier for FerrisKeyVerifier {
    async fn verify(&self, token: &str) -> Result<Person, AuthError> {
        let header = jsonwebtoken::decode_header(token).map_err(rejected)?;
        if header.alg != Algorithm::RS256 {
            return Err(AuthError::Rejected(format!(
                "signed with {:?}, not RS256",
                header.alg
            )));
        }
        let kid = header
            .kid
            .ok_or_else(|| AuthError::Rejected("no kid".into()))?;
        let key = self.keys.get(&kid).await?;
        let token =
            jsonwebtoken::decode::<Claims>(token, &key, &self.validation).map_err(rejected)?;
        Person::try_from(token.claims)
    }
}

fn rejected(error: jsonwebtoken::errors::Error) -> AuthError {
    AuthError::Rejected(error.to_string())
}
