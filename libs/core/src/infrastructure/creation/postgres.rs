use std::collections::HashMap;

use calada_common::CoreError;
use calada_macros::repository;
use serde_json::Value;
use uuid::Uuid;

use crate::{
    domain::{
        audit::AuditAction,
        creation::{
            PendingCreation, PendingDatabase, ProjectRef, Subject, ports::CreationRepository,
        },
        identifier::Identifier,
        person::{Person, PersonId},
        resources::Resources,
        team::Organization,
    },
    infrastructure::postgres::{SharedTx, invalid_row, map_sqlx_error},
};

#[repository(domain = Creation, backend = Postgres)]
pub struct PgCreationRepository<'tx> {
    tx: SharedTx<'tx>,
}

struct CreationRow {
    id: Uuid,
    action: String,
    actor_id: String,
    actor_name: String,
    organization_id: String,
    organization_name: String,
    project_id: String,
    project_name: String,
    service_name: Option<String>,
    cpu_millicores: i64,
    memory_mib: i64,
    storage_mib: i64,
    changes: Value,
}

impl TryFrom<CreationRow> for PendingCreation {
    type Error = CoreError;

    fn try_from(row: CreationRow) -> Result<Self, Self::Error> {
        let total = Resources {
            cpu_millicores: row.cpu_millicores,
            memory_mib: row.memory_mib,
            storage_mib: row.storage_mib,
        };
        let restored = row.action == AuditAction::ServiceRestore.as_str();
        let subject = match row.service_name {
            Some(name) => Subject::Database(pending_database(name, total, restored)?),
            None => Subject::Project(total),
        };
        Ok(Self {
            id: row.id,
            actor: Person {
                id: PersonId::try_from(row.actor_id).map_err(invalid_row)?,
                name: row.actor_name,
            },
            organization: Organization {
                id: Identifier::try_from(row.organization_id).map_err(invalid_row)?,
                name: row.organization_name,
            },
            project: ProjectRef {
                id: Identifier::try_from(row.project_id).map_err(invalid_row)?,
                name: row.project_name,
            },
            subject,
            changes: serde_json::from_value(row.changes).map_err(invalid_row)?,
        })
    }
}

fn pending_database(
    name: String,
    total: Resources,
    restored: bool,
) -> Result<PendingDatabase, CoreError> {
    Ok(PendingDatabase {
        name: Identifier::try_from(name).map_err(invalid_row)?,
        total,
        restored,
    })
}

impl PgCreationRepository<'_> {
    async fn databases(
        &mut self,
        project: Option<&Identifier>,
    ) -> Result<HashMap<Identifier, Vec<PendingDatabase>>, CoreError> {
        let mut tx = self.tx.lock().await;
        let rows = sqlx::query!(
            r#"
            SELECT action, project_id, service_name AS "service_name!", cpu_millicores, memory_mib,
                   storage_mib
            FROM provisioning.pending_creations
            WHERE service_name IS NOT NULL AND ($1::text IS NULL OR project_id = $1)
            "#,
            project.map(Identifier::as_str),
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        let mut databases = HashMap::<_, Vec<_>>::new();
        for row in rows {
            let project = Identifier::try_from(row.project_id).map_err(invalid_row)?;
            let total = Resources {
                cpu_millicores: row.cpu_millicores,
                memory_mib: row.memory_mib,
                storage_mib: row.storage_mib,
            };
            let restored = row.action == AuditAction::ServiceRestore.as_str();
            let database = pending_database(row.service_name, total, restored)?;
            databases.entry(project).or_default().push(database);
        }
        Ok(databases)
    }
}

impl CreationRepository for PgCreationRepository<'_> {
    async fn insert(&mut self, creation: &PendingCreation) -> Result<bool, CoreError> {
        let mut tx = self.tx.lock().await;
        let changes = serde_json::to_value(&creation.changes).map_err(invalid_row)?;
        let action = creation.action();
        let (database, total) = match &creation.subject {
            Subject::Project(quota) => (None, *quota),
            Subject::Database(database) => (Some(database), database.total),
        };
        sqlx::query!(
            r#"
            INSERT INTO provisioning.pending_creations
                (id, action, organization_id, project_id, project_name, actor_id, actor_name, changes,
                 service_kind, service_name, cpu_millicores, memory_mib, storage_mib)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8,
                    CASE WHEN $9::text IS NOT NULL THEN 'database' END, $9, $10, $11, $12)
            ON CONFLICT (project_id, service_name) DO NOTHING
            "#,
            creation.id,
            action.as_str(),
            creation.organization.id.as_str(),
            creation.project.id.as_str(),
            creation.project.name,
            creation.actor.id.as_str(),
            creation.actor.name,
            changes,
            database.map(|database| database.name.as_str()),
            total.cpu_millicores,
            total.memory_mib,
            total.storage_mib,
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

    async fn is_creating_in(&mut self, organization: &Identifier) -> Result<bool, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_scalar!(
            r#"
            SELECT EXISTS (SELECT 1 FROM provisioning.pending_creations WHERE organization_id = $1)
            AS "found!"
            "#,
            organization.as_str(),
        )
        .fetch_one(&mut ***tx)
        .await
        .map_err(map_sqlx_error)
    }

    async fn databases_of(
        &mut self,
        project: &Identifier,
    ) -> Result<Vec<PendingDatabase>, CoreError> {
        let mut found = self.databases(Some(project)).await?;
        Ok(found.remove(project).unwrap_or_default())
    }

    async fn every_database(
        &mut self,
    ) -> Result<HashMap<Identifier, Vec<PendingDatabase>>, CoreError> {
        self.databases(None).await
    }

    async fn abandoned(&mut self) -> Result<Vec<PendingCreation>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            CreationRow,
            r#"
            SELECT c.id, c.action, c.actor_id, c.actor_name,
                   o.id AS organization_id, o.name AS organization_name,
                   c.project_id, c.project_name, c.service_name,
                   c.cpu_millicores, c.memory_mib, c.storage_mib, c.changes
            FROM provisioning.pending_creations c
            JOIN directory.organizations o ON o.id = c.organization_id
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
