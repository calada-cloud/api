use std::str::FromStr;

use reqwest::{Certificate, Client, ClientBuilder};
use thiserror::Error;

#[derive(Debug, Clone, Default)]
pub struct Authorities(Vec<Certificate>);

#[derive(Debug, Error)]
pub enum InvalidAuthorities {
    #[error("there is no certificate in PEM")]
    Missing,

    #[error("a certificate cannot be read")]
    Unreadable(#[from] reqwest::Error),
}

impl Authorities {
    pub(super) fn trusted_by(&self, client: ClientBuilder) -> ClientBuilder {
        self.0.iter().cloned().fold(client, |client, authority| {
            client.add_root_certificate(authority)
        })
    }
}

impl FromStr for Authorities {
    type Err = InvalidAuthorities;

    fn from_str(pem: &str) -> Result<Self, Self::Err> {
        let authorities = Self(Certificate::from_pem_bundle(pem.as_bytes())?);
        if authorities.0.is_empty() {
            return Err(InvalidAuthorities::Missing);
        }
        // reqwest only reads what is inside the PEM when it builds a client.
        authorities.trusted_by(Client::builder()).build()?;
        Ok(authorities)
    }
}
