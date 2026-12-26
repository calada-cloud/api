use super::{Database, Endpoint};

const DATABASE: &str = "app";
const FIRST_VERSION_WITH_SIGN_IN: u32 = 18;

/// How `psql` signs in to a database, whatever the database.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatabaseSignIn {
    issuer: String,
    client_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Connection {
    pub endpoint: Endpoint,
    pub database: &'static str,
    pub issuer: String,
    pub client_id: String,
}

impl DatabaseSignIn {
    /// `None` when the issuer is not in `https`: `psql` refuses it.
    pub fn new(issuer: String, client_id: String) -> Option<Self> {
        issuer
            .starts_with("https://")
            .then_some(Self { issuer, client_id })
    }

    pub fn connection(&self, database: &Database) -> Option<Connection> {
        let major = database.version.split('.').next()?.parse::<u32>().ok()?;
        if major < FIRST_VERSION_WITH_SIGN_IN {
            return None;
        }
        Some(Connection {
            endpoint: database.external_endpoint.clone()?,
            database: DATABASE,
            issuer: self.issuer.clone(),
            client_id: self.client_id.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_issuer_that_psql_refuses_gives_no_sign_in() {
        let sign_in = |issuer: &str| DatabaseSignIn::new(issuer.to_owned(), "psql".to_owned());
        assert!(sign_in("https://id.example.org/realms/calada").is_some());
        assert!(sign_in("http://id.example.org/realms/calada").is_none());
    }
}
