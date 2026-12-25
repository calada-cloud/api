use calada_common::CoreError;
use calada_macros::repository;

use crate::{
    domain::{
        identifier::Identifier,
        person::PersonId,
        team::{Organization, Role, Team, ports::TeamRepository},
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

impl PgTeamRepository<'_> {
    /// With the role of `person` in each team.
    async fn select(
        &mut self,
        team: Option<&Identifier>,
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
            WHERE $1::text IS NULL OR t.id = $1
            ORDER BY t.name COLLATE "und-x-icu", t.id
            "#,
            team.map(Identifier::as_str),
            person.map(PersonId::as_str),
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .into_iter()
        .map(TryFrom::try_from)
        .collect()
    }
}

impl TeamRepository for PgTeamRepository<'_> {
    async fn find(
        &mut self,
        team: &Identifier,
        person: &PersonId,
    ) -> Result<Option<(Team, Option<Role>)>, CoreError> {
        let found = self.select(Some(team), Some(person)).await?;
        Ok(found.into_iter().next())
    }

    async fn list(&mut self) -> Result<Vec<Team>, CoreError> {
        let found = self.select(None, None).await?;
        Ok(found.into_iter().map(|(team, _)| team).collect())
    }
}
