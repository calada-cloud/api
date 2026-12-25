use calada_common::CoreError;
use calada_macros::repository;
use uuid::Uuid;

use crate::{
    domain::{
        creation::PendingCreation,
        identifier::Identifier,
        person::Caller,
        project::{Project, ports::ProjectRepository},
        team::{Organization, Role, Team},
    },
    infrastructure::postgres::{SharedTx, invalid_row, map_sqlx_error},
};

#[repository(domain = Project, backend = Postgres)]
pub struct PgProjectRepository<'tx> {
    tx: SharedTx<'tx>,
}

struct ProjectRow {
    id: String,
    uid: Uuid,
    name: String,
    team_id: String,
    team_name: String,
    organization_id: String,
    organization_name: String,
    role: Option<String>,
}

impl TryFrom<ProjectRow> for Project {
    type Error = CoreError;

    fn try_from(row: ProjectRow) -> Result<Self, Self::Error> {
        Ok(Self {
            id: Identifier::try_from(row.id).map_err(invalid_row)?,
            uid: row.uid,
            name: row.name,
            team: Team {
                id: Identifier::try_from(row.team_id).map_err(invalid_row)?,
                name: row.team_name,
                organization: Organization {
                    id: Identifier::try_from(row.organization_id).map_err(invalid_row)?,
                    name: row.organization_name,
                },
            },
            role: row
                .role
                .map(Role::try_from)
                .transpose()
                .map_err(invalid_row)?,
        })
    }
}

impl ProjectRepository for PgProjectRepository<'_> {
    async fn list(&mut self, caller: &Caller) -> Result<Vec<Project>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            ProjectRow,
            r#"
            SELECT p.id, p.uid, p.name, t.id AS team_id, t.name AS team_name,
                   o.id AS organization_id, o.name AS organization_name, m.role AS "role?"
            FROM directory.projects p
            JOIN directory.teams t ON t.id = p.team_id
            JOIN directory.organizations o ON o.id = t.organization_id
            LEFT JOIN directory.members m ON m.team_id = t.id AND m.person_id = $1
            WHERE $2 OR m.person_id IS NOT NULL
            ORDER BY p.name COLLATE "und-x-icu", p.id
            "#,
            caller.person.id.as_str(),
            caller.infra,
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .into_iter()
        .map(Project::try_from)
        .collect()
    }

    async fn exists(&mut self, project: &Identifier) -> Result<bool, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM directory.projects WHERE id = $1) AS "exists!""#,
            project.as_str(),
        )
        .fetch_one(&mut ***tx)
        .await
        .map_err(map_sqlx_error)
    }

    async fn insert(&mut self, creation: &PendingCreation) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            "INSERT INTO directory.projects (id, uid, team_id, name) VALUES ($1, $2, $3, $4)",
            creation.project.id.as_str(),
            creation.id,
            creation.team.id.as_str(),
            creation.project.name,
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }
}
