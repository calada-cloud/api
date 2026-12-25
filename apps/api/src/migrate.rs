use anyhow::Context;
use calada_args::DatabaseArgs;
use calada_core::infrastructure::postgres;
use clap::Args;

#[derive(Debug, Args)]
pub struct MigrateArgs {
    #[command(flatten)]
    database: DatabaseArgs,
}

pub async fn run(args: MigrateArgs) -> anyhow::Result<()> {
    let pool = postgres::connect(&args.database.url, 1)
        .await
        .context("connecting to postgres")?;
    postgres::migrate(&pool).await.context("migrating")?;
    tracing::info!("the database is up to date");
    Ok(())
}
