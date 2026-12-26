use std::collections::HashMap;

use calada_common::CoreError;
use calada_macros::repository;

use crate::{
    domain::{
        creation::ProjectRef,
        identifier::Identifier,
        person::{Person, PersonId},
        team::{
            Member, Organization, Role, Team, TeamDetails,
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
    role: Option<String>,
}

impl TryFrom<TeamRow> for (Team, Option<Role>) {
    type Error = CoreError;

    fn try_from(row: TeamRow) -> Result<Self, Self::Error> {
        let team = Team {
            id: Identifier::try_from(row.id).map_err(invalid_row)?,
            name: row.name,
            organization: Organization {
                id: Identifier::try_from(row.organization_id).map_err(invalid_row)?,
                name: row.organization_name,
            },
        };
        let role = row.role.map(Role::try_from).transpose();
        Ok((team, role.map_err(invalid_row)?))
    }
}

struct ProjectRefRow {
    team_id: String,
    id: String,
    name: String,
}

struct MemberRow {
    team_id: String,
    person_id: String,
    person_name: String,
    role: String,
}

impl TryFrom<ProjectRefRow> for ProjectRef {
    type Error = CoreError;

    fn try_from(row: ProjectRefRow) -> Result<Self, Self::Error> {
        Ok(Self {
            id: Identifier::try_from(row.id).map_err(invalid_row)?,
            name: row.name,
        })
    }
}

impl TryFrom<MemberRow> for Member {
    type Error = CoreError;

    fn try_from(row: MemberRow) -> Result<Self, Self::Error> {
        Ok(Self {
            person: Person {
                id: PersonId::try_from(row.person_id).map_err(invalid_row)?,
                name: row.person_name,
            },
            role: Role::try_from(row.role).map_err(invalid_row)?,
        })
    }
}

impl PgTeamRepository<'_> {
    /// With the role of `person` in each team.
    async fn select(
        &mut self,
        team: Option<&Identifier>,
        organization: Option<&Identifier>,
        person: Option<&PersonId>,
    ) -> Result<Vec<(Team, Option<Role>)>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            TeamRow,
            r#"
            SELECT t.id, t.name, o.id AS organization_id, o.name AS organization_name, m.role AS "role?"
            FROM directory.teams t
            JOIN directory.organizations o ON o.id = t.organization_id
            LEFT JOIN directory.members m ON m.team_id = t.id AND m.person_id = $2
            WHERE ($1::text IS NULL OR t.id = $1) AND ($3::text IS NULL OR t.organization_id = $3)
            ORDER BY t.name COLLATE "und-x-icu", t.id
            "#,
            team.map(Identifier::as_str),
            person.map(PersonId::as_str),
            organization.map(Identifier::as_str),
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .into_iter()
        .map(TryFrom::try_from)
        .collect()
    }

    async fn projects_of(
        &mut self,
        teams: &[String],
    ) -> Result<HashMap<String, Vec<ProjectRef>>, CoreError> {
        let mut tx = self.tx.lock().await;
        let rows = sqlx::query_as!(
            ProjectRefRow,
            r#"
            SELECT team_id, id, name
            FROM directory.projects
            WHERE team_id = ANY ($1)
            ORDER BY name COLLATE "und-x-icu", id
            "#,
            teams,
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        let mut projects = HashMap::<_, Vec<_>>::new();
        for row in rows {
            let team = row.team_id.clone();
            projects.entry(team).or_default().push(row.try_into()?);
        }
        Ok(projects)
    }

    async fn members_of(
        &mut self,
        teams: &[String],
    ) -> Result<HashMap<String, Vec<Member>>, CoreError> {
        let mut tx = self.tx.lock().await;
        let rows = sqlx::query_as!(
            MemberRow,
            r#"
            SELECT m.team_id, p.id AS person_id, p.name AS person_name, m.role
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
            let team = row.team_id.clone();
            members.entry(team).or_default().push(row.try_into()?);
        }
        Ok(members)
    }
}

impl TeamRepository for PgTeamRepository<'_> {
    async fn find(
        &mut self,
        team: &Identifier,
        person: &PersonId,
    ) -> Result<Option<(Team, Option<Role>)>, CoreError> {
        let found = self.select(Some(team), None, Some(person)).await?;
        Ok(found.into_iter().next())
    }

    async fn list(&mut self) -> Result<Vec<Team>, CoreError> {
        let found = self.select(None, None, None).await?;
        Ok(found.into_iter().map(|(team, _)| team).collect())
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

    async fn has_other_owner(
        &mut self,
        team: &Identifier,
        person: &PersonId,
    ) -> Result<bool, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_scalar!(
            r#"
            SELECT EXISTS (
                SELECT 1 FROM directory.members
                WHERE team_id = $1 AND person_id <> $2 AND role = 'owner'
            ) AS "found!"
            "#,
            team.as_str(),
            person.as_str(),
        )
        .fetch_one(&mut ***tx)
        .await
        .map_err(map_sqlx_error)
    }

    async fn set_member(
        &mut self,
        team: &Identifier,
        person: &PersonId,
        role: Role,
    ) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            INSERT INTO directory.members (team_id, person_id, role) VALUES ($1, $2, $3)
            ON CONFLICT (team_id, person_id) DO UPDATE SET role = excluded.role
            "#,
            team.as_str(),
            person.as_str(),
            role.as_str(),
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

    async fn details(
        &mut self,
        selection: TeamSelection<'_>,
    ) -> Result<Vec<TeamDetails>, CoreError> {
        let (team, organization) = match selection {
            TeamSelection::All => (None, None),
            TeamSelection::OfOrganization(organization) => (None, Some(organization)),
            TeamSelection::One(team) => (Some(team), None),
        };
        let teams = self.select(team, organization, None).await?;
        let ids = teams
            .iter()
            .map(|(team, _)| team.id.to_string())
            .collect::<Vec<_>>();
        let mut projects = self.projects_of(&ids).await?;
        let mut members = self.members_of(&ids).await?;
        Ok(teams
            .into_iter()
            .map(|(team, _)| TeamDetails {
                projects: projects.remove(team.id.as_str()).unwrap_or_default(),
                members: members.remove(team.id.as_str()).unwrap_or_default(),
                team,
            })
            .collect())
    }
}
