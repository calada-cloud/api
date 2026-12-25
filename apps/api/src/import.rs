use std::{fs::File, path::PathBuf};

use anyhow::Context;
use calada_args::DatabaseArgs;
use calada_core::{
    ImportUseCase,
    domain::directory::{Directory, file::DirectoryFile},
    infrastructure::postgres,
};
use clap::Args;

#[derive(Debug, Args)]
pub struct ImportArgs {
    /// See examples/teams.yaml
    file: PathBuf,
    #[command(flatten)]
    database: DatabaseArgs,
}

pub async fn run(args: ImportArgs) -> anyhow::Result<()> {
    let place = || format!("reading {}", args.file.display());
    let file = File::open(&args.file).with_context(place)?;
    let file: DirectoryFile = serde_yaml_ng::from_reader(file).with_context(place)?;
    let directory = Directory::try_from(file).with_context(place)?;

    let pool = postgres::connect(&args.database.url, 1)
        .await
        .context("connecting to postgres")?;
    let report = ImportUseCase::new(pool).import(&directory).await?;
    tracing::info!(teams = report.imported, "imported");
    for team in report.not_in_the_file {
        tracing::warn!(%team, "not in the file: its members and quota did not change");
    }
    Ok(())
}
