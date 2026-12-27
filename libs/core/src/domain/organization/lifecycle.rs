use calada_common::{CoreError, TakenBy};
use uuid::Uuid;

use super::{
    OrganizationDetails, OrganizationRole, may_create_organizations, may_delete, may_rename,
    ports::OrganizationRepository,
};
use crate::domain::{
    audit::{AuditAction, AuditEntry, AuditOutcome, Change, ports::AuditRepository},
    creation::{Decision, ports::CreationRepository},
    directory::ports::IdentifierRepository,
    identifier::{DisplayName, Identified, Identifier},
    person::Caller,
    project::ports::ProjectRepository,
    quota::ports::QuotaRepository,
    team::{Organization, ports::TeamRepository},
};

pub struct OrganizationLifecycle<O, T, R, Q, C, I, A> {
    pub organizations: O,
    pub teams: T,
    pub projects: R,
    pub quotas: Q,
    pub creations: C,
    pub identifiers: I,
    pub audit: A,
}

impl<O, T, R, Q, C, I, A> OrganizationLifecycle<O, T, R, Q, C, I, A>
where
    O: OrganizationRepository,
    T: TeamRepository,
    R: ProjectRepository,
    Q: QuotaRepository,
    C: CreationRepository,
    I: IdentifierRepository,
    A: AuditRepository,
{
    pub async fn create(
        mut self,
        caller: &Caller,
        name: &DisplayName,
    ) -> Result<Decision<OrganizationDetails>, CoreError> {
        let changes = [Change::set("/name", name.as_str())];
        let result = match may_create_organizations(caller).into_result() {
            Ok(()) => self.found(name).await?,
            Err(refusal) => Err(refusal),
        };
        let organization = result.as_ref().ok();
        let action = AuditAction::OrganizationCreate;
        let outcome = AuditOutcome::of(&result);
        self.record(caller, organization, action, outcome, &changes)
            .await?;
        Ok(Decision::from(result.map(|organization| {
            OrganizationDetails {
                organization,
                role: None,
                members: Vec::new(),
            }
        })))
    }

    pub async fn rename(
        mut self,
        caller: &Caller,
        organization: &Identifier,
        name: &DisplayName,
    ) -> Result<Decision<OrganizationDetails>, CoreError> {
        let (mut current, role) = self.find(caller, organization).await?;
        let mut changes = vec![Change::set("/name", name.as_str())];
        let result = match may_rename(caller, role).into_result() {
            Ok(()) => {
                self.quotas.lock_organization(&current.id).await?;
                current = self.find(caller, organization).await?.0;
                changes = name_changes(&current.name, name.as_str());
                self.replace_name(&current, name).await?
            }
            Err(refusal) => Err(refusal),
        };
        let action = AuditAction::OrganizationUpdate;
        let outcome = AuditOutcome::of(&result);
        let written = result.as_ref().unwrap_or(&current);
        self.record(caller, Some(written), action, outcome, &changes)
            .await?;
        let organization = match result {
            Ok(organization) => organization,
            Err(refusal) => return Ok(Decision::Refused(refusal)),
        };
        let members = self.organizations.members(&organization.id).await?;
        Ok(Decision::Allowed(OrganizationDetails {
            organization,
            role,
            members,
        }))
    }

    pub async fn delete(
        mut self,
        caller: &Caller,
        organization: &Identifier,
    ) -> Result<Decision<()>, CoreError> {
        let (organization, role) = self.find(caller, organization).await?;
        let result = match may_delete(caller, role).into_result() {
            Ok(()) => self.remove(&organization.id).await?,
            Err(refusal) => Err(refusal),
        };
        let action = AuditAction::OrganizationDelete;
        let outcome = AuditOutcome::of(&result);
        self.record(caller, Some(&organization), action, outcome, &[])
            .await?;
        Ok(Decision::from(result))
    }

    async fn find(
        &mut self,
        caller: &Caller,
        organization: &Identifier,
    ) -> Result<(Organization, Option<OrganizationRole>), CoreError> {
        let found = self
            .organizations
            .find(organization, &caller.person.id)
            .await?;
        found.ok_or(CoreError::NotFound)
    }

    async fn found(
        &mut self,
        name: &DisplayName,
    ) -> Result<Result<Organization, CoreError>, CoreError> {
        let kind = Identified::Organization;
        let identifiers = self.identifiers.lock_identifiers(kind).await?;
        if identifiers.is_taken(kind, name, None) {
            return Ok(Err(name_taken(name)));
        }
        let organization = Organization {
            id: identifiers.first_unused(name),
            name: name.as_str().to_owned(),
        };
        self.organizations.insert(&organization).await?;
        self.quotas.open_organization(&organization.id).await?;
        Ok(Ok(organization))
    }

    async fn replace_name(
        &mut self,
        current: &Organization,
        name: &DisplayName,
    ) -> Result<Result<Organization, CoreError>, CoreError> {
        let kind = Identified::Organization;
        let identifiers = self.identifiers.lock_identifiers(kind).await?;
        if identifiers.is_taken(kind, name, Some(&current.id)) {
            return Ok(Err(name_taken(name)));
        }
        let renamed = Organization {
            id: current.id.clone(),
            name: name.as_str().to_owned(),
        };
        self.organizations.rename(&renamed).await?;
        Ok(Ok(renamed))
    }

    async fn remove(
        &mut self,
        organization: &Identifier,
    ) -> Result<Result<(), CoreError>, CoreError> {
        self.quotas.lock_organization(organization).await?;
        let has_project = self.projects.exists_in(organization).await?;
        if has_project || self.creations.is_creating_in(organization).await? {
            let message = "Delete the projects of this organization first.";
            return Ok(Err(CoreError::NotEmpty(message.to_owned())));
        }
        self.teams.delete_of_organization(organization).await?;
        self.quotas.delete_organization_limit(organization).await?;
        self.organizations.delete(organization).await?;
        Ok(Ok(()))
    }

    async fn record(
        &mut self,
        caller: &Caller,
        organization: Option<&Organization>,
        action: AuditAction,
        outcome: AuditOutcome,
        changes: &[Change],
    ) -> Result<(), CoreError> {
        let entry = AuditEntry {
            id: Uuid::now_v7(),
            actor: &caller.person,
            action,
            outcome,
            organization,
            team: None,
            project: None,
            database: None,
            beneficiary: None,
            member: None,
            changes,
        };
        self.audit.append(&entry).await
    }
}

fn name_changes(before: &str, after: &str) -> Vec<Change> {
    match before == after {
        true => Vec::new(),
        false => vec![Change::between("/name", before.into(), after.into())],
    }
}

fn name_taken(name: &DisplayName) -> CoreError {
    let message = format!("An organization already has the name {}.", name.as_str());
    CoreError::NameTaken(TakenBy::Organization, message)
}
