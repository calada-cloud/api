use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use jsonwebtoken::{
    DecodingKey,
    jwk::{AlgorithmParameters, Jwk, PublicKeyUse},
};
use reqwest::Client;
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::Value;
use tokio::sync::{Mutex, RwLock};

use super::authorities::Authorities;
use crate::domain::errors::AuthError;

const HTTP_TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Copy)]
pub struct KeyRefresh {
    pub maximum_age: Duration,
    pub pause_after_success: Duration,
    pub pause_after_failure: Duration,
}

impl Default for KeyRefresh {
    fn default() -> Self {
        Self {
            maximum_age: Duration::from_secs(600),
            pause_after_success: Duration::from_secs(30),
            pause_after_failure: Duration::from_secs(5),
        }
    }
}

struct Fetched {
    keys: HashMap<String, DecodingKey>,
    at: Instant,
}

struct Attempt {
    at: Instant,
    outcome: Result<(), AuthError>,
}

pub struct SigningKeys {
    issuer: String,
    http: Client,
    refresh: KeyRefresh,
    fetched: RwLock<Option<Fetched>>,
    last_attempt: Mutex<Option<Attempt>>,
}

#[derive(Deserialize)]
struct Discovery {
    issuer: String,
    jwks_uri: String,
}

#[derive(Deserialize)]
struct Jwks {
    keys: Vec<Value>,
}

impl SigningKeys {
    pub fn new(
        issuer: &str,
        authorities: &Authorities,
        refresh: KeyRefresh,
    ) -> Result<Self, reqwest::Error> {
        let http = authorities.trusted_by(Client::builder().timeout(HTTP_TIMEOUT));
        Ok(Self {
            issuer: issuer.to_owned(),
            http: http.build()?,
            refresh,
            fetched: RwLock::new(None),
            last_attempt: Mutex::new(None),
        })
    }

    pub async fn get(&self, kid: &str) -> Result<DecodingKey, AuthError> {
        if let Some((key, age)) = self.cached(kid).await {
            if age < self.refresh.maximum_age {
                return Ok(key);
            }
            // An unreachable FerrisKey must not sign everyone out: the known key is used meanwhile.
            return match self.refresh_unless_running().await {
                Ok(()) => self.known(kid).await,
                Err(error) => {
                    tracing::warn!(%error, "signing keys are out of date");
                    Ok(key)
                }
            };
        }
        self.refresh(&mut *self.last_attempt.lock().await).await?;
        self.known(kid).await
    }

    async fn cached(&self, kid: &str) -> Option<(DecodingKey, Duration)> {
        let fetched = self.fetched.read().await;
        let fetched = fetched.as_ref()?;
        let key = fetched.keys.get(kid)?;
        Some((key.clone(), fetched.at.elapsed()))
    }

    async fn known(&self, kid: &str) -> Result<DecodingKey, AuthError> {
        let cached = self.cached(kid).await;
        cached
            .map(|(key, _)| key)
            .ok_or_else(|| AuthError::Rejected(format!("unknown signing key {kid:?}")))
    }

    async fn refresh_unless_running(&self) -> Result<(), AuthError> {
        match self.last_attempt.try_lock() {
            Ok(mut last) => self.refresh(&mut last).await,
            Err(_) => Ok(()),
        }
    }

    async fn refresh(&self, last: &mut Option<Attempt>) -> Result<(), AuthError> {
        if let Some(attempt) = last.as_ref() {
            let pause = match attempt.outcome {
                Ok(()) => self.refresh.pause_after_success,
                Err(_) => self.refresh.pause_after_failure,
            };
            if attempt.at.elapsed() < pause {
                return attempt.outcome.clone();
            }
        }
        let outcome = match self.fetch().await {
            Ok(keys) => {
                let at = Instant::now();
                *self.fetched.write().await = Some(Fetched { keys, at });
                Ok(())
            }
            Err(error) => Err(error),
        };
        *last = Some(Attempt {
            at: Instant::now(),
            outcome: outcome.clone(),
        });
        outcome
    }

    async fn fetch(&self) -> Result<HashMap<String, DecodingKey>, AuthError> {
        let base = self.issuer.trim_end_matches('/');
        let discovery: Discovery = self
            .get_json(&format!("{base}/.well-known/openid-configuration"))
            .await?;
        if discovery.issuer != self.issuer {
            return Err(AuthError::Unavailable(format!(
                "{} says its issuer is {}",
                self.issuer, discovery.issuer
            )));
        }
        let jwks: Jwks = self.get_json(&discovery.jwks_uri).await?;
        Ok(jwks.keys.into_iter().filter_map(signing_key).collect())
    }

    async fn get_json<T: DeserializeOwned>(&self, url: &str) -> Result<T, AuthError> {
        let unavailable = |error: reqwest::Error| AuthError::Unavailable(error.to_string());
        let response = self.http.get(url).send().await.map_err(unavailable)?;
        let response = response.error_for_status().map_err(unavailable)?;
        response.json().await.map_err(unavailable)
    }
}

fn signing_key(value: Value) -> Option<(String, DecodingKey)> {
    let jwk: Jwk = serde_json::from_value(value).ok()?;
    let rsa = matches!(jwk.algorithm, AlgorithmParameters::RSA(_));
    let signs = matches!(
        jwk.common.public_key_use,
        None | Some(PublicKeyUse::Signature)
    );
    if !rsa || !signs {
        return None;
    }
    let key = DecodingKey::from_jwk(&jwk).ok()?;
    Some((jwk.common.key_id?, key))
}
