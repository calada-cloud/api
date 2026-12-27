use calada_common::CoreError;
use calada_macros::transactional;

use super::CaladaUseCase;
use crate::domain::{
    creation::{CreationOutcome, Decision, PendingCreation, Subject, ports::CreationRepository},
    identifier::Identifier,
    person::{Caller, PersonId},
    project::{
        CreateProject, Project,
        ports::{ProjectRepository, ProjectSpaces},
        service::{ProjectService, ReservedProject, SettlementService},
    },
    service::ports::Databases,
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
        let outcome = ProjectSpaces::create(&self.platform, &project.id, creation.id).await;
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
        let mut result = Ok(());
        for creation in self.abandoned_creations().await? {
            // One creation that cannot be settled must not hold the others.
            if let Err(error) = self.settle_abandoned(&creation).await {
                tracing::warn!(id = %creation.id, %error, "a creation is not settled yet");
                result = Err(error);
            }
        }
        result
    }

    async fn settle_abandoned(&self, creation: &PendingCreation) -> Result<(), CoreError> {
        let outcome = match &creation.subject {
            Subject::Project(_) | Subject::Team(_) => {
                let platform = &self.platform;
                ProjectSpaces::outcome(platform, &creation.project.id, creation.id).await?
            }
            Subject::Database(database) => {
                let project = self
                    .project(&creation.project.id, &creation.actor.id)
                    .await?;
                let project = project.ok_or(CoreError::NotFound)?;
                let platform = &self.platform;
                let outcome =
                    Databases::outcome(platform, &project, &database.name, creation.id).await?;
                outcome.split().0
            }
        };
        tracing::info!(id = %creation.id, ?outcome, "settling an interrupted creation");
        self.settle(creation, outcome).await.map(|_| ())
    }

    #[transactional(team, quota, creation, directory, audit)]
    async fn reserve_project(
        &self,
        caller: &Caller,
        command: CreateProject,
    ) -> Result<Decision<ReservedProject>, CoreError> {
        ProjectService {
            teams: team_repository,
            quotas: quota_repository,
            creations: creation_repository,
            identifiers: directory_repository,
            audit: audit_repository,
            quota: self.project_quota,
        }
        .reserve(caller, command)
        .await
    }

    #[transactional(organization, team, project, quota, creation, audit)]
    pub(super) async fn settle(
        &self,
        creation: &PendingCreation,
        outcome: CreationOutcome,
    ) -> Result<Decision<()>, CoreError> {
        SettlementService {
            organizations: organization_repository,
            teams: team_repository,
            projects: project_repository,
            quotas: quota_repository,
            creations: creation_repository,
            audit: audit_repository,
        }
        .settle(creation, outcome)
        .await
    }

    #[transactional(project)]
    pub(super) async fn project(
        &self,
        project: &Identifier,
        person: &PersonId,
    ) -> Result<Option<Project>, CoreError> {
        project_repository.find(project, person).await
    }

    #[transactional(creation)]
    async fn abandoned_creations(&self) -> Result<Vec<PendingCreation>, CoreError> {
        creation_repository.abandoned().await
    }
}
