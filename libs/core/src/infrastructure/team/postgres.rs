use std::collections::HashMap;

use calada_common::CoreError;
use calada_macros::repository;

use crate::{
    domain::{
        creation::ProjectRef,
        identifier::Identifier,
        person::{Caller, Person, PersonId},
        team::{
            Organization, Role, Team, TeamDetails,
            ports::{TeamRepository, TeamSelection},
        },
    },
    infrastructure::postgres::{SharedTx, invalid_row, map_sqlx_error},
};

#[repository(domain = Team, backend = Postgres)]
pub struct PgTeamRepository<'tx> {
    tx: SharedTx<'tx>,
}

struct TeamRow {
    id: String,
    name: String,
    organization_id: String,
    organization_name: String,
}

impl TryFrom<TeamRow> for Team {
    type Error = CoreError;

    fn try_from(row: TeamRow) -> Result<Self, Self::Error> {
        Ok(Self {
            id: Identifier::try_from(row.id).map_err(invalid_row)?,
            name: row.name,
            organization: Organization {
                id: Identifier::try_from(row.organization_id).map_err(invalid_row)?,
                name: row.organization_name,
            },
        })
    }
}

impl PgTeamRepository<'_> {
    async fn select(&mut self, selection: TeamSelection<'_>) -> Result<Vec<Team>, CoreError> {
        let (team, organization) = match selection {
            TeamSelection::OfOrganization(organization) => (None, Some(organization)),
            TeamSelection::One(team) => (Some(team), None),
        };
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            TeamRow,
            r#"
            SELECT t.id, t.name, o.id AS organization_id, o.name AS organization_name
            FROM directory.teams t
            JOIN directory.organizations o ON o.id = t.organization_id
            WHERE t.id = $1 OR t.organization_id = $2
            ORDER BY t.name COLLATE "und-x-icu", t.id
            "#,
            team.map(Identifier::as_str),
            organization.map(Identifier::as_str),
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .into_iter()
        .map(Team::try_from)
        .collect()
    }

    async fn projects_of(
        &mut self,
        teams: &[String],
        caller: &Caller,
    ) -> Result<HashMap<String, Vec<(ProjectRef, Role)>>, CoreError> {
        let mut tx = self.tx.lock().await;
        let rows = sqlx::query!(
            r#"
            SELECT t.team_id, t.role, p.id, p.name
            FROM directory.project_teams t
            JOIN directory.projects p ON p.id = t.project_id
            WHERE t.team_id = ANY ($1) AND ($2 OR directory.role_on(p.id, $3) IS NOT NULL)
            ORDER BY p.name COLLATE "und-x-icu", p.id
            "#,
            teams,
            caller.infra,
            caller.person.id.as_str(),
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        let mut projects = HashMap::<_, Vec<_>>::new();
        for row in rows {
            let project = ProjectRef {
                id: Identifier::try_from(row.id).map_err(invalid_row)?,
                name: row.name,
            };
            let role = Role::try_from(row.role).map_err(invalid_row)?;
            projects
                .entry(row.team_id)
                .or_default()
                .push((project, role));
        }
        Ok(projects)
    }

    async fn members_of(
        &mut self,
        teams: &[String],
    ) -> Result<HashMap<String, Vec<Person>>, CoreError> {
        let mut tx = self.tx.lock().await;
        let rows = sqlx::query!(
            r#"
            SELECT m.team_id, p.id, p.name
            FROM directory.members m
            JOIN directory.people p ON p.id = m.person_id
            WHERE m.team_id = ANY ($1)
            ORDER BY p.name COLLATE "und-x-icu", p.id
            "#,
            teams,
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        let mut members = HashMap::<_, Vec<_>>::new();
        for row in rows {
            let person = Person {
                id: PersonId::try_from(row.id).map_err(invalid_row)?,
                name: row.name,
            };
            members.entry(row.team_id).or_default().push(person);
        }
        Ok(members)
    }
}

impl TeamRepository for PgTeamRepository<'_> {
    async fn find(&mut self, team: &Identifier) -> Result<Option<Team>, CoreError> {
        let found = self.select(TeamSelection::One(team)).await?;
        Ok(found.into_iter().next())
    }

    async fn lock(&mut self, team: &Identifier) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            "SELECT id FROM directory.teams WHERE id = $1 FOR UPDATE",
            team.as_str(),
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .map(|_| ())
        .ok_or(CoreError::NotFound)
    }

    async fn insert(&mut self, team: &Team) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            "INSERT INTO directory.teams (id, organization_id, name) VALUES ($1, $2, $3)",
            team.id.as_str(),
            team.organization.id.as_str(),
            team.name,
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }

    async fn delete(&mut self, team: &Identifier) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            "DELETE FROM directory.members WHERE team_id = $1",
            team.as_str()
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        sqlx::query!("DELETE FROM directory.teams WHERE id = $1", team.as_str())
            .execute(&mut ***tx)
            .await
            .map(|_| ())
            .map_err(map_sqlx_error)
    }

    async fn delete_of_organization(&mut self, organization: &Identifier) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        // Nobody can be added to a team that is locked.
        sqlx::query!(
            "SELECT id FROM directory.teams WHERE organization_id = $1 ORDER BY id FOR UPDATE",
            organization.as_str(),
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        sqlx::query!(
            r#"
            DELETE FROM directory.members
            WHERE team_id IN (SELECT id FROM directory.teams WHERE organization_id = $1)
            "#,
            organization.as_str(),
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        sqlx::query!(
            "DELETE FROM directory.teams WHERE organization_id = $1",
            organization.as_str(),
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }

    async fn add_member(&mut self, team: &Identifier, person: &PersonId) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            INSERT INTO directory.members (team_id, person_id) VALUES ($1, $2)
            ON CONFLICT (team_id, person_id) DO NOTHING
            "#,
            team.as_str(),
            person.as_str(),
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }

    async fn remove_member(
        &mut self,
        team: &Identifier,
        person: &PersonId,
    ) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            "DELETE FROM directory.members WHERE team_id = $1 AND person_id = $2",
            team.as_str(),
            person.as_str(),
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }

    async fn remove_from_every_team(
        &mut self,
        organization: &Identifier,
        person: &PersonId,
    ) -> Result<Vec<Team>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            TeamRow,
            r#"
            WITH removed AS (
                DELETE FROM directory.members m
                USING directory.teams t
                WHERE t.id = m.team_id AND t.organization_id = $1 AND m.person_id = $2
                RETURNING t.id, t.name, t.organization_id
            )
            SELECT r.id, r.name, o.id AS organization_id, o.name AS organization_name
            FROM removed r
            JOIN directory.organizations o ON o.id = r.organization_id
            ORDER BY r.id
            "#,
            organization.as_str(),
            person.as_str(),
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .into_iter()
        .map(Team::try_from)
        .collect()
    }

    async fn details(
        &mut self,
        selection: TeamSelection<'_>,
        caller: &Caller,
    ) -> Result<Vec<TeamDetails>, CoreError> {
        let teams = self.select(selection).await?;
        let ids = teams
            .iter()
            .map(|team| team.id.to_string())
            .collect::<Vec<_>>();
        let mut projects = self.projects_of(&ids, caller).await?;
        let mut members = self.members_of(&ids).await?;
        Ok(teams
            .into_iter()
            .map(|team| TeamDetails {
                members: members.remove(team.id.as_str()).unwrap_or_default(),
                projects: projects.remove(team.id.as_str()).unwrap_or_default(),
                team,
            })
            .collect())
    }
}
