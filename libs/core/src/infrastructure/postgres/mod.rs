mod error;
mod tx;

use std::{str::FromStr, time::Duration};

use calada_common::CoreError;
use sqlx::{
    PgPool,
    migrate::MigrateError,
    postgres::{PgConnectOptions, PgPoolOptions},
};

pub use error::map_sqlx_error;
pub use tx::{SharedTx, with_tx};

const ACQUIRE_TIMEOUT: Duration = Duration::from_secs(3);

pub async fn connect(url: &str, max_connections: u32) -> Result<PgPool, CoreError> {
    let options = PgConnectOptions::from_str(url).map_err(map_sqlx_error)?;
    tracing::info!(
        host = options.get_host(),
        port = options.get_port(),
        database = options.get_database().unwrap_or_default(),
        "connecting to postgres"
    );
    PgPoolOptions::new()
        .max_connections(max_connections)
        .acquire_timeout(ACQUIRE_TIMEOUT)
        .connect_with(options)
        .await
        .map_err(map_sqlx_error)
}

pub async fn migrate(pool: &PgPool) -> Result<(), MigrateError> {
    sqlx::migrate!("../../migrations").run(pool).await
}

/// A row that breaks a rule of the domain although the schema accepts it.
pub(crate) fn invalid_row(error: impl std::fmt::Display) -> CoreError {
    CoreError::Internal(format!("invalid row: {error}"))
}

pub async fn ping(pool: &PgPool) -> Result<(), CoreError> {
    sqlx::query("SELECT 1")
        .execute(pool)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
}
