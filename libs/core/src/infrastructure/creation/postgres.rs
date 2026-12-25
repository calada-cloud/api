use calada_common::CoreError;
use calada_macros::repository;
use serde_json::Value;
use uuid::Uuid;

use crate::{
    domain::{
        creation::{PendingCreation, ProjectRef, ports::CreationRepository},
        identifier::Identifier,
        person::{Person, PersonId},
        team::{Organization, Team},
    },
    infrastructure::postgres::{SharedTx, invalid_row, map_sqlx_error},
};

#[repository(domain = Creation, backend = Postgres)]
pub struct PgCreationRepository<'tx> {
    tx: SharedTx<'tx>,
}

struct CreationRow {
    id: Uuid,
    actor_id: String,
    actor_name: String,
    team_id: String,
    team_name: String,
    organization_id: String,
    organization_name: String,
    project_id: String,
    project_name: String,
    changes: Value,
}

impl TryFrom<CreationRow> for PendingCreation {
    type Error = CoreError;

    fn try_from(row: CreationRow) -> Result<Self, Self::Error> {
        Ok(Self {
            id: row.id,
            actor: Person {
                id: PersonId::try_from(row.actor_id).map_err(invalid_row)?,
                name: row.actor_name,
            },
            team: Team {
                id: Identifier::try_from(row.team_id).map_err(invalid_row)?,
                name: row.team_name,
                organization: Organization {
                    id: Identifier::try_from(row.organization_id).map_err(invalid_row)?,
                    name: row.organization_name,
                },
            },
            project: ProjectRef {
                id: Identifier::try_from(row.project_id).map_err(invalid_row)?,
                name: row.project_name,
            },
            changes: serde_json::from_value(row.changes).map_err(invalid_row)?,
        })
    }
}

impl CreationRepository for PgCreationRepository<'_> {
    async fn insert(&mut self, creation: &PendingCreation) -> Result<bool, CoreError> {
        let mut tx = self.tx.lock().await;
        let changes = serde_json::to_value(&creation.changes).map_err(invalid_row)?;
        sqlx::query!(
            r#"
            INSERT INTO provisioning.pending_creations
                (id, action, team_id, project_id, project_name, actor_id, actor_name, changes)
            VALUES ($1, 'project.create', $2, $3, $4, $5, $6, $7)
            ON CONFLICT (project_id, service_name) DO NOTHING
            "#,
            creation.id,
            creation.team.id.as_str(),
            creation.project.id.as_str(),
            creation.project.name,
            creation.actor.id.as_str(),
            creation.actor.name,
            changes,
        )
        .execute(&mut ***tx)
        .await
        .map(|done| done.rows_affected() == 1)
        .map_err(map_sqlx_error)
    }

    async fn remove(&mut self, id: Uuid) -> Result<bool, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            "DELETE FROM provisioning.pending_creations WHERE id = $1",
            id
        )
        .execute(&mut ***tx)
        .await
        .map(|done| done.rows_affected() == 1)
        .map_err(map_sqlx_error)
    }

    async fn abandoned(&mut self) -> Result<Vec<PendingCreation>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            CreationRow,
            r#"
            SELECT c.id, c.actor_id, c.actor_name, t.id AS team_id, t.name AS team_name,
                   o.id AS organization_id, o.name AS organization_name,
                   c.project_id, c.project_name, c.changes
            FROM provisioning.pending_creations c
            JOIN directory.teams t ON t.id = c.team_id
            JOIN directory.organizations o ON o.id = t.organization_id
            WHERE c.created_at < now() - INTERVAL '2 minutes'
            ORDER BY c.created_at
            "#,
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .into_iter()
        .map(PendingCreation::try_from)
        .collect()
    }
}
