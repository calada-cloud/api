use std::slice;

use calada_common::CoreError;
use calada_macros::transactional;

use super::CaladaUseCase;
use crate::domain::{
    audit::AuditedBeneficiary,
    creation::Decision,
    identifier::Identifier,
    person::{Caller, Person, ports::PersonRepository},
    project::Project,
    service::{
        Availability, CreateDatabase, CreationMark, Database, DatabaseDetails, DatabasePatch,
        DeletedDatabase, LastRequest,
        access::{AccessRole, Beneficiary, BeneficiaryKind},
        change::ServiceChange,
        creation::{ReservedDatabase, ServiceCreation},
        ports::Databases,
    },
};

impl CaladaUseCase {
    pub async fn list_services(
        &self,
        caller: &Caller,
        project: &Identifier,
    ) -> Result<Vec<Database>, CoreError> {
        let project = self.visible_project(caller, project).await?;
        self.platform.list(&[project]).await
    }

    pub async fn list_all_services(&self, caller: &Caller) -> Result<Vec<Database>, CoreError> {
        if !caller.infra {
            return Err(CoreError::Forbidden);
        }
        let projects = self.list_projects(caller).await?;
        self.platform.list(&projects).await
    }

    pub async fn list_deleted_services(
        &self,
        caller: &Caller,
        project: &Identifier,
    ) -> Result<Vec<DeletedDatabase>, CoreError> {
        let project = self.visible_project(caller, project).await?;
        Ok(self.platform.inventory(&[project]).await?.deleted)
    }

    pub async fn recover_database(
        &self,
        caller: &Caller,
        project: &Identifier,
        name: &Identifier,
    ) -> Result<DatabaseDetails, CoreError> {
        let recovered = self.bring_back_database(caller, project, name).await?;
        let mut database = recovered.into_result()?;
        database.availability = Availability::Starting;
        database.last_request = LastRequest::Pending;
        database.created_by = None;
        database.access.items.clear();
        Ok(DatabaseDetails {
            database,
            created_by: None,
            access_names: Vec::new(),
            connection: None,
        })
    }

    pub async fn get_service(
        &self,
        caller: &Caller,
        project: &Identifier,
        name: &Identifier,
    ) -> Result<DatabaseDetails, CoreError> {
        let project = self.visible_project(caller, project).await?;
        let database = self.platform.find(&project, name).await?;
        self.with_names(database.ok_or(CoreError::NotFound)?).await
    }

    pub async fn create_database(
        &self,
        caller: &Caller,
        project: &Identifier,
        command: CreateDatabase,
    ) -> Result<DatabaseDetails, CoreError> {
        let reserved = self.reserve_database(caller, project, &command).await?;
        let ReservedDatabase { creation, project } = reserved.into_result()?;
        let mark = CreationMark {
            id: creation.id,
            actor: creation.actor.id.clone(),
        };
        let outcome = Databases::create(&self.platform, &project, &command, &mark).await;
        let (outcome, database) = outcome.split();
        self.settle(&creation, outcome).await?.into_result()?;
        let mut database = database
            .ok_or_else(|| CoreError::Internal("a creation without a database".to_owned()))?;
        // The operator may not have seen it yet, but the database was accepted.
        database.availability = Availability::Starting;
        database.last_request = LastRequest::Pending;
        Ok(DatabaseDetails {
            database,
            created_by: Some(creation.actor),
            access_names: Vec::new(),
            connection: None,
        })
    }

    pub async fn update_database(
        &self,
        caller: &Caller,
        project: &Identifier,
        name: &Identifier,
        patch: &DatabasePatch,
    ) -> Result<DatabaseDetails, CoreError> {
        let changed = self.change_database(caller, project, name, patch).await?;
        self.with_names(changed.into_result()?).await
    }

    pub async fn delete_database(
        &self,
        caller: &Caller,
        project: &Identifier,
        name: &Identifier,
    ) -> Result<(), CoreError> {
        let removed = self.remove_database(caller, project, name).await?;
        removed.into_result()
    }

    #[transactional(project, quota, creation, audit)]
    async fn change_database(
        &self,
        caller: &Caller,
        project: &Identifier,
        name: &Identifier,
        patch: &DatabasePatch,
    ) -> Result<Decision<Database>, CoreError> {
        ServiceChange {
            projects: project_repository,
            quotas: quota_repository,
            creations: creation_repository,
            audit: audit_repository,
            databases: &self.platform,
        }
        .update(caller, project, name, patch)
        .await
    }

    #[transactional(project, quota, creation, audit)]
    async fn remove_database(
        &self,
        caller: &Caller,
        project: &Identifier,
        name: &Identifier,
    ) -> Result<Decision<()>, CoreError> {
        ServiceChange {
            projects: project_repository,
            quotas: quota_repository,
            creations: creation_repository,
            audit: audit_repository,
            databases: &self.platform,
        }
        .delete(caller, project, name)
        .await
    }

    #[transactional(project, quota, creation, audit)]
    async fn bring_back_database(
        &self,
        caller: &Caller,
        project: &Identifier,
        name: &Identifier,
    ) -> Result<Decision<Database>, CoreError> {
        ServiceChange {
            projects: project_repository,
            quotas: quota_repository,
            creations: creation_repository,
            audit: audit_repository,
            databases: &self.platform,
        }
        .recover(caller, project, name)
        .await
    }

    /// Without a role, the access is removed.
    pub async fn set_access(
        &self,
        caller: &Caller,
        project: &Identifier,
        name: &Identifier,
        beneficiary: &Beneficiary,
        role: Option<AccessRole>,
    ) -> Result<(), CoreError> {
        let display = self.beneficiary_name(beneficiary).await?;
        let beneficiary = AuditedBeneficiary {
            beneficiary,
            name: &display,
        };
        let changed = self.change_access(caller, project, name, beneficiary, role);
        changed.await?.into_result()
    }

    #[transactional(person)]
    async fn beneficiary_name(&self, beneficiary: &Beneficiary) -> Result<String, CoreError> {
        let id = beneficiary.id().to_owned();
        if beneficiary.kind() != BeneficiaryKind::User {
            return Ok(id);
        }
        let mut names = person_repository.names(slice::from_ref(&id)).await?;
        Ok(names.remove(&id).unwrap_or(id))
    }

    #[transactional(project, quota, creation, audit)]
    async fn change_access(
        &self,
        caller: &Caller,
        project: &Identifier,
        name: &Identifier,
        beneficiary: AuditedBeneficiary<'_>,
        role: Option<AccessRole>,
    ) -> Result<Decision<()>, CoreError> {
        ServiceChange {
            projects: project_repository,
            quotas: quota_repository,
            creations: creation_repository,
            audit: audit_repository,
            databases: &self.platform,
        }
        .set_access(caller, project, name, beneficiary, role)
        .await
    }

    pub(super) async fn visible_project(
        &self,
        caller: &Caller,
        project: &Identifier,
    ) -> Result<Project, CoreError> {
        let project = self.project(project, &caller.person.id).await?;
        project
            .filter(|project| caller.infra || project.role.is_some())
            .ok_or(CoreError::NotFound)
    }

    #[transactional(project, quota, creation, audit)]
    async fn reserve_database(
        &self,
        caller: &Caller,
        project: &Identifier,
        command: &CreateDatabase,
    ) -> Result<Decision<ReservedDatabase>, CoreError> {
        ServiceCreation {
            projects: project_repository,
            quotas: quota_repository,
            creations: creation_repository,
            audit: audit_repository,
            databases: &self.platform,
        }
        .reserve(caller, project, command)
        .await
    }

    #[transactional(person)]
    async fn with_names(&self, database: Database) -> Result<DatabaseDetails, CoreError> {
        let accesses = database.access.items.iter().map(|access| access.id.clone());
        let creator = database.created_by.iter().map(ToString::to_string);
        let ids = accesses.chain(creator).collect::<Vec<_>>();
        let names = person_repository.names(&ids).await?;
        let name_of = |id: &str| names.get(id).cloned().unwrap_or_else(|| id.to_owned());
        Ok(DatabaseDetails {
            created_by: database.created_by.clone().map(|id| Person {
                name: name_of(id.as_str()),
                id,
            }),
            access_names: database
                .access
                .items
                .iter()
                .map(|access| match access.kind.as_str() {
                    "User" => name_of(&access.id),
                    _ => access.id.clone(),
                })
                .collect(),
            connection: self
                .sign_in
                .as_deref()
                .and_then(|sign_in| sign_in.connection(&database)),
            database,
        })
    }
}
