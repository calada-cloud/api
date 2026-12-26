use anyhow::Context;
use calada_api::router;
use calada_args::{AuthArgs, DatabaseArgs, KubernetesArgs, NewProjectArgs, ServerArgs};
use calada_auth::{Authorities, FerrisKeyVerifier, KeyRefresh};
use calada_core::{
    CaladaUseCase,
    domain::{
        person::{InfraTeam, PersonId},
        resources::{ResourceKind, Resources},
        service::connection::DatabaseSignIn,
    },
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
    #[command(flatten)]
    new_project: NewProjectArgs,
}

pub async fn run(args: ServeArgs) -> anyhow::Result<()> {
    let project_quota = project_quota(&args.new_project)?;
    let authorities = match &args.auth.ca {
        Some(pem) => pem.parse().context("AUTH_CA is invalid")?,
        None => Authorities::default(),
    };
    let pool = postgres::connect(&args.database.url, args.database.max_connections)
        .await
        .context("connecting to postgres")?;
    let platform = KubernetesPlatform::connect(args.kubernetes.context)
        .await
        .context("set KUBE_CONTEXT to run outside of the cluster")?;
    let infra = infra_team(args.auth.infra_team)?;
    let sign_in = args.auth.psql_client_id.and_then(|client_id| {
        let sign_in = DatabaseSignIn::new(args.auth.issuer.clone(), client_id);
        if sign_in.is_none() {
            tracing::warn!("AUTH_PSQL_CLIENT_ID is ignored: psql needs an AUTH_ISSUER in https");
        }
        sign_in
    });
    let usecase =
        CaladaUseCase::new(pool, platform, infra, project_quota).with_database_sign_in(sign_in);
    let state = AppState {
        usecase: usecase.clone(),
        verifier: FerrisKeyVerifier::new(
            &args.auth.issuer,
            &args.auth.audience,
            &authorities,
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

fn project_quota(args: &NewProjectArgs) -> anyhow::Result<Resources> {
    let parse = |kind: ResourceKind, quantity: &str| {
        kind.parse(quantity)
            .with_context(|| format!("the {} of a new project is invalid", kind.as_str()))
    };
    Ok(Resources {
        cpu_millicores: parse(ResourceKind::Cpu, &args.cpu)?,
        memory_mib: parse(ResourceKind::Memory, &args.memory)?,
        storage_mib: parse(ResourceKind::Storage, &args.storage)?,
    })
}

fn infra_team(subjects: Vec<String>) -> anyhow::Result<InfraTeam> {
    subjects
        .into_iter()
        .map(|subject| subject.trim().to_owned())
        .filter(|subject| !subject.is_empty())
        .map(|subject| PersonId::try_from(subject).context("INFRA_TEAM is invalid"))
        .collect()
}
