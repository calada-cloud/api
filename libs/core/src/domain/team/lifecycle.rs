use calada_common::{CoreError, TakenBy};
use uuid::Uuid;

use super::{Organization, Team, may_delete_team, ports::TeamRepository};
use crate::domain::{
    audit::{AuditAction, AuditEntry, AuditOutcome, Change, ports::AuditRepository},
    creation::{
        Decision, Founding, PendingCreation, ProjectRef, Subject, ports::CreationRepository,
    },
    directory::ports::IdentifierRepository,
    identifier::{DisplayName, Identified, Identifier},
    organization::{may_create_teams, ports::OrganizationRepository},
    person::{Caller, Person, PersonId, ports::PersonRepository},
    project::{Project, ports::ProjectRepository, service::claim_project},
    quota::{check_growth, ports::QuotaRepository},
    resources::Resources,
    service::ports::Databases,
};

#[derive(Debug, Clone)]
pub struct CreateTeam {
    pub organization: Identifier,
    pub name: DisplayName,
    pub project: DisplayName,
    pub owner: PersonId,
}

impl CreateTeam {
    fn changes(&self) -> Vec<Change> {
        vec![
            Change::set("/name", self.name.as_str()),
            Change::set("/organization/id", self.organization.as_str()),
            Change::set("/project/name", self.project.as_str()),
            Change::set("/owner", self.owner.to_string()),
        ]
    }
}

pub struct TeamCreation<O, P, Q, C, I, A> {
    pub organizations: O,
    pub people: P,
    pub quotas: Q,
    pub creations: C,
    pub identifiers: I,
    pub audit: A,
    pub quota: Resources,
}

impl<O, P, Q, C, I, A> TeamCreation<O, P, Q, C, I, A>
where
    O: OrganizationRepository,
    P: PersonRepository,
    Q: QuotaRepository,
    C: CreationRepository,
    I: IdentifierRepository,
    A: AuditRepository,
{
    pub async fn reserve(
        mut self,
        caller: &Caller,
        command: CreateTeam,
    ) -> Result<Decision<PendingCreation>, CoreError> {
        let person = &caller.person.id;
        let found = self
            .organizations
            .find(&command.organization, person)
            .await?;
        let Some((organization, role)) = found else {
            return Ok(Decision::Refused(CoreError::NotFound));
        };
        let result = match may_create_teams(caller, role).into_result() {
            Ok(()) => match self.people.find(&command.owner).await? {
                Some(owner) => self.hold(caller, &organization, &command, owner).await?,
                None => {
                    let unknown = CoreError::invalid("/owner", "Nobody has this identity.");
                    return Ok(Decision::Refused(unknown));
                }
            },
            Err(refusal) => Err(refusal),
        };
        if let Err(refusal) = &result {
            let changes = command.changes();
            let entry = refused(caller, &organization, refusal, &changes);
            self.audit.append(&entry).await?;
        }
        Ok(Decision::from(result))
    }

    async fn hold(
        &mut self,
        caller: &Caller,
        organization: &Organization,
        command: &CreateTeam,
        owner: Person,
    ) -> Result<Result<PendingCreation, CoreError>, CoreError> {
        let shared = self.quotas.lock_organization(&organization.id).await?;
        let kind = Identified::Team;
        let teams = self.identifiers.lock_identifiers(kind).await?;
        if teams.is_taken(kind, &command.name, None) {
            return Ok(Err(team_name_taken(command.name.identifier())));
        }
        let team = Team {
            id: teams.first_unused(&command.name),
            name: command.name.as_str().to_owned(),
            organization: organization.clone(),
        };
        let projects = self
            .identifiers
            .lock_identifiers(Identified::Project)
            .await?;
        let project = match claim_project(&projects, &command.project) {
            Ok(id) => ProjectRef {
                id,
                name: command.project.as_str().to_owned(),
            },
            Err(refusal) => return Ok(Err(refusal)),
        };
        let given = self.quotas.given(&organization.id).await?;
        let holder = format!("The organization {}", organization.name);
        if let Err(refusal) = check_growth(self.quota, shared.minus(given), &holder) {
            return Ok(Err(refusal));
        }
        let creation = PendingCreation {
            id: Uuid::now_v7(),
            actor: caller.person.clone(),
            team,
            project,
            subject: Subject::Team(Founding {
                owner,
                quota: self.quota,
            }),
            changes: command.changes(),
        };
        if !self.creations.insert(&creation).await? {
            return Ok(Err(team_name_taken(&creation.team.id)));
        }
        Ok(Ok(creation))
    }
}

fn refused<'a>(
    caller: &'a Caller,
    organization: &'a Organization,
    refusal: &CoreError,
    changes: &'a [Change],
) -> AuditEntry<'a> {
    AuditEntry {
        id: Uuid::now_v7(),
        actor: &caller.person,
        action: AuditAction::TeamCreate,
        outcome: AuditOutcome::Refused(refusal.clone()),
        organization: Some(organization),
        team: None,
        project: None,
        database: None,
        beneficiary: None,
        member: None,
        changes,
    }
}

fn team_name_taken(team: &Identifier) -> CoreError {
    let message = format!("A team already uses the identifier {team}.");
    CoreError::NameTaken(TakenBy::Team, message)
}

pub struct TeamDeletion<'a, O, T, R, Q, C, A, D> {
    pub organizations: O,
    pub teams: T,
    pub projects: R,
    pub quotas: Q,
    pub creations: C,
    pub audit: A,
    pub databases: &'a D,
}

impl<O, T, R, Q, C, A, D> TeamDeletion<'_, O, T, R, Q, C, A, D>
where
    O: OrganizationRepository,
    T: TeamRepository,
    R: ProjectRepository,
    Q: QuotaRepository,
    C: CreationRepository,
    A: AuditRepository,
    D: Databases,
{
    pub async fn delete(
        mut self,
        caller: &Caller,
        team: &Identifier,
    ) -> Result<Decision<()>, CoreError> {
        let person = &caller.person.id;
        let Some((team, role)) = self.teams.find(team, person).await? else {
            return Ok(Decision::Refused(CoreError::NotFound));
        };
        let found = self
            .organizations
            .find(&team.organization.id, person)
            .await?;
        let organization_role = found.and_then(|(_, role)| role);
        let result = match may_delete_team(caller, role, organization_role).into_result() {
            Ok(()) => self.remove(&team).await,
            Err(refusal) => Err(refusal),
        };
        let entry = AuditEntry {
            id: Uuid::now_v7(),
            actor: &caller.person,
            action: AuditAction::TeamDelete,
            outcome: AuditOutcome::of(&result),
            organization: Some(&team.organization),
            team: Some(&team),
            project: None,
            database: None,
            beneficiary: None,
            member: None,
            changes: &[],
        };
        self.audit.append(&entry).await?;
        Ok(Decision::from(result))
    }

    async fn remove(&mut self, team: &Team) -> Result<(), CoreError> {
        self.quotas.lock_organization(&team.organization.id).await?;
        // No project can be reserved any more: once none is pending, the list is complete.
        if self.creations.is_creating_in(&team.id).await? {
            return Err(not_empty());
        }
        let projects = self.projects.of_team(&team.id).await?;
        for project in &projects {
            self.quotas.lock(&project.id).await?;
        }
        self.teams.lock(&team.id).await?;
        self.check_empty(&team.id, &projects).await?;
        self.quotas.delete_of_team(&team.id).await?;
        self.projects.delete_of_team(&team.id).await?;
        self.teams.delete(&team.id).await
    }

    async fn check_empty(
        &mut self,
        team: &Identifier,
        projects: &[Project],
    ) -> Result<(), CoreError> {
        if self.creations.is_creating_in(team).await? {
            return Err(not_empty());
        }
        let inventory = self.databases.inventory(projects).await?;
        match inventory.databases.is_empty() && inventory.deleted.is_empty() {
            true => Ok(()),
            false => Err(not_empty()),
        }
    }
}

fn not_empty() -> CoreError {
    CoreError::NotEmpty("A project of this team still has a service.".to_owned())
}
