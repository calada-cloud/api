mod openapi;
mod router;

use anyhow::Context;
use calada_args::{AuthArgs, DatabaseArgs, LogArgs, ServerArgs};
use calada_auth::{FerrisKeyVerifier, KeyRefresh};
use calada_core::{
    CaladaUseCase,
    domain::person::{InfraTeam, PersonId},
    infrastructure::postgres,
};
use calada_handlers::AppState;
use clap::Parser;
use tokio::{
    net::TcpListener,
    signal::unix::{SignalKind, signal},
};
use tracing_subscriber::EnvFilter;

#[derive(Debug, Parser)]
#[command(name = "calada-api", version)]
struct Args {
    #[command(flatten)]
    server: ServerArgs,
    #[command(flatten)]
    database: DatabaseArgs,
    #[command(flatten)]
    auth: AuthArgs,
    #[command(flatten)]
    log: LogArgs,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();
    let args = Args::parse();
    init_logs(&args.log)?;

    let pool = postgres::connect(&args.database.url, args.database.max_connections)
        .await
        .context("connecting to postgres")?;
    let state = AppState {
        usecase: CaladaUseCase::new(pool, infra_team(args.auth.infra_team)?),
        verifier: FerrisKeyVerifier::new(
            &args.auth.issuer,
            &args.auth.audience,
            KeyRefresh::default(),
        )?,
    };
    let app = router::router(state, &args.server.allowed_origins)?;

    let mut terminate = signal(SignalKind::terminate()).context("listening for SIGTERM")?;
    let address = format!("{}:{}", args.server.host, args.server.port);
    let listener = TcpListener::bind(&address)
        .await
        .with_context(|| format!("binding {address}"))?;
    tracing::info!(%address, "api listening");
    axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = terminate.recv() => {}
            }
        })
        .await?;
    Ok(())
}

fn infra_team(subjects: Vec<String>) -> anyhow::Result<InfraTeam> {
    subjects
        .into_iter()
        .map(|subject| subject.trim().to_owned())
        .filter(|subject| !subject.is_empty())
        .map(|subject| PersonId::try_from(subject).context("INFRA_TEAM is invalid"))
        .collect()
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
