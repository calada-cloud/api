mod import;
mod maintenance;
mod migrate;
mod serve;

use anyhow::Context;
use calada_args::LogArgs;
use clap::{Parser, Subcommand};
use tracing_subscriber::EnvFilter;

#[derive(Debug, Parser)]
#[command(name = "calada-api", version)]
struct Args {
    #[command(subcommand)]
    command: Command,
    #[command(flatten)]
    log: LogArgs,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Answer the requests of the console and the CLI
    Serve(Box<serve::ServeArgs>),
    /// Bring the schemas of the database up to date
    Migrate(migrate::MigrateArgs),
    /// Read organizations, teams, members and quotas from a YAML file
    Import(import::ImportArgs),
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();
    let args = Args::parse();
    init_logs(&args.log)?;
    match args.command {
        Command::Serve(args) => serve::run(*args).await,
        Command::Migrate(args) => migrate::run(args).await,
        Command::Import(args) => import::run(args).await,
    }
}

fn init_logs(args: &LogArgs) -> anyhow::Result<()> {
    let logs = tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_new(&args.filter).context("LOG_FILTER is invalid")?)
        .with_writer(std::io::stderr);
    if args.json {
        logs.json().init();
    } else {
        logs.init();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::Args;

    #[test]
    fn the_command_line_definition_is_valid() {
        Args::command().debug_assert();
    }
}
