use std::fmt;

use clap::{Args, builder::NonEmptyStringValueParser};

#[derive(Debug, Clone, Args)]
pub struct ServerArgs {
    #[arg(long = "server-host", env = "SERVER_HOST", default_value = "0.0.0.0")]
    pub host: String,

    #[arg(long = "server-port", env = "SERVER_PORT", default_value_t = 4200)]
    pub port: u16,

    #[arg(
        long = "allowed-origins",
        env = "ALLOWED_ORIGINS",
        value_delimiter = ',',
        default_value = "http://localhost:5173"
    )]
    pub allowed_origins: Vec<String>,
}

#[derive(Clone, Args)]
pub struct DatabaseArgs {
    #[arg(long = "database-url", env = "DATABASE_URL", hide_env_values = true)]
    pub url: String,

    #[arg(
        long = "database-max-connections",
        env = "DATABASE_MAX_CONNECTIONS",
        default_value_t = 10
    )]
    pub max_connections: u32,
}

impl fmt::Debug for DatabaseArgs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DatabaseArgs")
            .field("url", &"***")
            .field("max_connections", &self.max_connections)
            .finish()
    }
}

#[derive(Debug, Clone, Args)]
pub struct AuthArgs {
    /// The FerrisKey realm, exactly as it appears in the `iss` claim
    #[arg(long = "auth-issuer", env = "AUTH_ISSUER", value_parser = NonEmptyStringValueParser::new())]
    pub issuer: String,

    /// What the `aud` claim must contain
    #[arg(
        long = "auth-audience",
        env = "AUTH_AUDIENCE",
        default_value = "calada-api",
        value_parser = NonEmptyStringValueParser::new()
    )]
    pub audience: String,

    /// Certificate authorities in PEM to trust for FerrisKey, in addition to the public ones
    #[arg(long = "auth-ca", env = "AUTH_CA", value_parser = NonEmptyStringValueParser::new())]
    pub ca: Option<String>,

    /// The public FerrisKey client that people open databases with. Without it, the API does not say
    /// how to connect.
    #[arg(long = "auth-psql-client-id", env = "AUTH_PSQL_CLIENT_ID", value_parser = NonEmptyStringValueParser::new())]
    pub psql_client_id: Option<String>,

    /// The `sub` claims of the infra team, separated by commas
    #[arg(long = "infra-team", env = "INFRA_TEAM", value_delimiter = ',')]
    pub infra_team: Vec<String>,
}

#[derive(Debug, Clone, Args)]
pub struct KubernetesArgs {
    /// The kubeconfig context to use outside of the cluster. Without it, the API uses the service
    /// account of its pod, and never the current context.
    #[arg(long = "kube-context", env = "KUBE_CONTEXT", value_parser = NonEmptyStringValueParser::new())]
    pub context: Option<String>,
}

#[derive(Debug, Clone, Args)]
pub struct NewProjectArgs {
    /// The CPU quota that a project starts with
    #[arg(long = "new-project-cpu", env = "NEW_PROJECT_CPU", default_value = "2")]
    pub cpu: String,

    /// The memory quota that a project starts with
    #[arg(
        long = "new-project-memory",
        env = "NEW_PROJECT_MEMORY",
        default_value = "4Gi"
    )]
    pub memory: String,

    /// The storage quota that a project starts with
    #[arg(
        long = "new-project-storage",
        env = "NEW_PROJECT_STORAGE",
        default_value = "20Gi"
    )]
    pub storage: String,
}

#[derive(Debug, Clone, Args)]
pub struct LogArgs {
    #[arg(long = "log-filter", env = "LOG_FILTER", default_value = "info")]
    pub filter: String,

    #[arg(long = "log-json", env = "LOG_JSON", default_value_t = false)]
    pub json: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_database_url_is_never_printed() {
        let args = DatabaseArgs {
            url: "postgres://calada:secret@db/calada".into(),
            max_connections: 1,
        };
        assert!(!format!("{args:?}").contains("secret"));
    }
}
