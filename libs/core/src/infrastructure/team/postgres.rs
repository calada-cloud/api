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

impl TeamRepository for PgTeamRepository<'_> {
    async fn find(
        &mut self,
        team: &Identifier,
        person: &PersonId,
    ) -> Result<Option<(Team, Option<Role>)>, CoreError> {
        let mut tx = self.tx.lock().await;
        let row = sqlx::query!(
            r#"
            SELECT t.id, t.name, o.id AS organization_id, o.name AS organization_name, m.role AS "role?"
            FROM directory.teams t
            JOIN directory.organizations o ON o.id = t.organization_id
            LEFT JOIN directory.members m ON m.team_id = t.id AND m.person_id = $2
            WHERE t.id = $1
            "#,
            team.as_str(),
            person.as_str(),
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        let Some(row) = row else {
            return Ok(None);
        };
        let team = Team {
            id: Identifier::try_from(row.id).map_err(invalid_row)?,
            name: row.name,
            organization: Organization {
                id: Identifier::try_from(row.organization_id).map_err(invalid_row)?,
                name: row.organization_name,
            },
        };
        let role = row.role.map(Role::try_from).transpose();
        Ok(Some((team, role.map_err(invalid_row)?)))
    }
}
