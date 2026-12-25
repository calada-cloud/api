use anyhow::Context;
use calada_api::router;
use calada_args::{AuthArgs, DatabaseArgs, KubernetesArgs, ServerArgs};
use calada_auth::{FerrisKeyVerifier, KeyRefresh};
use calada_core::{
    CaladaUseCase,
    domain::person::{InfraTeam, PersonId},
    infrastructure::{kubernetes::KubernetesPlatform, postgres},
};
use calada_handlers::AppState;
use clap::Args;
use tokio::{
    net::TcpListener,
    signal::unix::{SignalKind, signal},
};

use crate::maintenance;

#[derive(Debug, Args)]
pub struct ServeArgs {
    #[command(flatten)]
    server: ServerArgs,
    #[command(flatten)]
    database: DatabaseArgs,
    #[command(flatten)]
    auth: AuthArgs,
    #[command(flatten)]
    kubernetes: KubernetesArgs,
}

pub async fn run(args: ServeArgs) -> anyhow::Result<()> {
    let pool = postgres::connect(&args.database.url, args.database.max_connections)
        .await
        .context("connecting to postgres")?;
    let platform = KubernetesPlatform::connect(args.kubernetes.context)
        .await
        .context("set KUBE_CONTEXT to run outside of the cluster")?;
    let usecase = CaladaUseCase::new(pool, platform, infra_team(args.auth.infra_team)?);
    let state = AppState {
        usecase: usecase.clone(),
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
    tokio::spawn(maintenance::run(usecase));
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
