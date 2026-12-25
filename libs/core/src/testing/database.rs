use std::str::FromStr;

use sqlx::{
    Connection, Executor, PgConnection, PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use uuid::Uuid;

use crate::infrastructure::postgres::migrate;

/// Runs `test` on a new database with every migration. Skipped without `DATABASE_URL`, unless
/// `REQUIRE_DATABASE_URL=1`.
pub async fn with_database(test: impl AsyncFnOnce(PgPool)) {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        let required = std::env::var("REQUIRE_DATABASE_URL").as_deref() == Ok("1");
        assert!(!required, "DATABASE_URL is required");
        eprintln!("skipped: DATABASE_URL is unset");
        return;
    };
    let options = PgConnectOptions::from_str(&url).unwrap();
    let name = format!("calada_test_{}", Uuid::now_v7().simple());
    let mut admin = PgConnection::connect_with(&options).await.unwrap();
    let create = format!("CREATE DATABASE {name}");
    admin.execute(create.as_str()).await.unwrap();

    let pool = PgPoolOptions::new()
        .max_connections(8)
        .connect_with(options.database(&name))
        .await
        .unwrap();
    migrate(&pool).await.unwrap();
    test(pool.clone()).await;

    pool.close().await;
    let drop = format!("DROP DATABASE {name} WITH (FORCE)");
    admin.execute(drop.as_str()).await.unwrap();
}
