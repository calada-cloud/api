use std::future::Future;

use calada_core::domain::person::Person;

use super::errors::AuthError;

pub trait TokenVerifier: Send + Sync {
    fn verify(&self, token: &str) -> impl Future<Output = Result<Person, AuthError>> + Send;
}
