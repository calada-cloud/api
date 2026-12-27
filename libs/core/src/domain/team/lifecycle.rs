use calada_common::{CoreError, TakenBy};
use uuid::Uuid;

use super::{Organization, Role, Team, TeamDetails, ports::TeamRepository, service::role_changes};
use crate::domain::{
    audit::{AuditAction, AuditEntry, AuditOutcome, Change, ports::AuditRepository},
    creation::{Decision, ProjectRef},
    directory::ports::IdentifierRepository,
    identifier::{DisplayName, Identified, Identifier},
    organization::{may_manage_teams, ports::OrganizationRepository},
    person::Caller,
    project::ports::{Holder, ProjectRepository},
    quota::ports::QuotaRepository,
};

#[derive(Debug, Clone)]
pub struct CreateTeam {
    pub organization: Identifier,
    pub name: DisplayName,
}

pub struct TeamLifecycle<O, T, R, Q, I, A> {
    pub organizations: O,
    pub teams: T,
    pub projects: R,
    pub quotas: Q,
    pub identifiers: I,
    pub audit: A,
}

impl<O, T, R, Q, I, A> TeamLifecycle<O, T, R, Q, I, A>
where
    O: OrganizationRepository,
    T: TeamRepository,
    R: ProjectRepository,
    Q: QuotaRepository,
    I: IdentifierRepository,
    A: AuditRepository,
{
    pub async fn create(
        mut self,
        caller: &Caller,
        command: CreateTeam,
    ) -> Result<Decision<TeamDetails>, CoreError> {
        let person = &caller.person.id;
        let found = self.organizations.find(&command.organization, person);
        let Some((organization, role)) = found.await? else {
            return Ok(Decision::Refused(CoreError::NotFound));
        };
        let result = match may_manage_teams(caller, role).into_result() {
            Ok(()) => self.found(&organization, &command.name).await?,
            Err(refusal) => Err(refusal),
        };
        let changes = [
            Change::set("/organization", organization.id.as_str()),
            Change::set("/name", command.name.as_str()),
        ];
        let entry = AuditEntry {
            team: result.as_ref().ok(),
            outcome: AuditOutcome::of(&result),
            changes: &changes,
            ..entry(caller, AuditAction::TeamCreate, &organization)
        };
        self.audit.append(&entry).await?;
        Ok(Decision::from(result.map(|team| TeamDetails {
            team,
            members: Vec::new(),
            projects: Vec::new(),
        })))
    }

    pub async fn delete(
        mut self,
        caller: &Caller,
        team: &Identifier,
    ) -> Result<Decision<()>, CoreError> {
        let Some(team) = self.teams.find(team).await? else {
            return Ok(Decision::Refused(CoreError::NotFound));
        };
        let organization = &team.organization;
        let found = self.organizations.find(&organization.id, &caller.person.id);
        let role = found.await?.and_then(|(_, role)| role);
        let result = may_manage_teams(caller, role).into_result();
        if result.is_ok() {
            self.teams.lock(&team.id).await?;
            let holder = Holder::Team(&team.id);
            let roles = self.projects.remove_roles(&organization.id, holder).await?;
            for (project, role) in &roles {
                self.record_lost_role(caller, &team, project, *role).await?;
            }
            self.teams.delete(&team.id).await?;
        }
        let entry = AuditEntry {
            team: Some(&team),
            outcome: AuditOutcome::of(&result),
            ..entry(caller, AuditAction::TeamDelete, organization)
        };
        self.audit.append(&entry).await?;
        Ok(Decision::from(result))
    }

    async fn found(
        &mut self,
        organization: &Organization,
        name: &DisplayName,
    ) -> Result<Result<Team, CoreError>, CoreError> {
        self.quotas.lock_organization(&organization.id).await?;
        let kind = Identified::Team;
        let identifiers = self.identifiers.lock_identifiers(kind).await?;
        if identifiers.is_taken(kind, name, None) {
            return Ok(Err(name_taken(name.identifier())));
        }
        let team = Team {
            id: identifiers.first_unused(name),
            name: name.as_str().to_owned(),
            organization: organization.clone(),
        };
        self.teams.insert(&team).await?;
        Ok(Ok(team))
    }

    async fn record_lost_role(
        &mut self,
        caller: &Caller,
        team: &Team,
        project: &ProjectRef,
        role: Role,
    ) -> Result<(), CoreError> {
        let changes = role_changes(Some(role.as_str()), None);
        let entry = AuditEntry {
            team: Some(team),
            project: Some(project),
            changes: &changes,
            ..entry(caller, AuditAction::ProjectRoleRemove, &team.organization)
        };
        self.audit.append(&entry).await
    }
}

fn entry<'a>(
    caller: &'a Caller,
    action: AuditAction,
    organization: &'a Organization,
) -> AuditEntry<'a> {
    AuditEntry {
        id: Uuid::now_v7(),
        actor: &caller.person,
        action,
        outcome: AuditOutcome::Allowed,
        organization: Some(organization),
        team: None,
        project: None,
        database: None,
        beneficiary: None,
        member: None,
        changes: &[],
    }
}

fn name_taken(team: &Identifier) -> CoreError {
    let message = format!("A team already uses the identifier {team}.");
    CoreError::NameTaken(TakenBy::Team, message)
}
