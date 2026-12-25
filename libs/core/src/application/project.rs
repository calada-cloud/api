use calada_common::CoreError;
use calada_macros::transactional;

use super::CaladaUseCase;
use crate::domain::{
    creation::{CreationOutcome, Decision, PendingCreation, ports::CreationRepository},
    person::Caller,
    project::{
        CreateProject, Project,
        ports::{ProjectRepository, ProjectSpaces},
        service::{ProjectService, ReservedProject, SettlementService},
    },
};

impl CaladaUseCase {
    #[transactional(project)]
    pub async fn list_projects(&self, caller: &Caller) -> Result<Vec<Project>, CoreError> {
        project_repository.list(caller).await
    }

    pub async fn create_project(
        &self,
        caller: &Caller,
        command: CreateProject,
    ) -> Result<Project, CoreError> {
        let ReservedProject { creation, role } =
            self.reserve_project(caller, command).await?.into_result()?;
        let project = &creation.project;
        let outcome = self.platform.create(&project.id, creation.id).await;
        self.settle(&creation, outcome).await?.into_result()?;
        Ok(Project {
            id: creation.project.id,
            uid: creation.id,
            name: creation.project.name,
            team: creation.team,
            role,
        })
    }

    /// Finishes the creations that a crash or an outage interrupted.
    pub async fn settle_abandoned_creations(&self) -> Result<(), CoreError> {
        for creation in self.abandoned_creations().await? {
            let project = &creation.project.id;
            let outcome = self.platform.outcome(project, creation.id).await?;
            tracing::info!(%project, id = %creation.id, ?outcome, "settling an interrupted creation");
            self.settle(&creation, outcome).await?;
        }
        Ok(())
    }

    #[transactional(team, project, creation, audit)]
    async fn reserve_project(
        &self,
        caller: &Caller,
        command: CreateProject,
    ) -> Result<Decision<ReservedProject>, CoreError> {
        ProjectService {
            teams: team_repository,
            projects: project_repository,
            creations: creation_repository,
            audit: audit_repository,
        }
        .reserve(caller, command)
        .await
    }

    #[transactional(project, creation, audit)]
    async fn settle(
        &self,
        creation: &PendingCreation,
        outcome: CreationOutcome,
    ) -> Result<Decision<()>, CoreError> {
        SettlementService {
            projects: project_repository,
            creations: creation_repository,
            audit: audit_repository,
        }
        .settle(creation, outcome)
        .await
    }

    #[transactional(creation)]
    async fn abandoned_creations(&self) -> Result<Vec<PendingCreation>, CoreError> {
        creation_repository.abandoned().await
    }
}
