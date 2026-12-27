use calada_common::CoreError;
use calada_macros::repository;
use uuid::Uuid;

use crate::{
    domain::{
        creation::{PendingCreation, ProjectRef},
        identifier::Identifier,
        person::{Caller, Person, PersonId},
        project::{
            Project,
            ports::{Holder, ProjectRepository},
        },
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
            organization: Organization {
                id: Identifier::try_from(row.organization_id).map_err(invalid_row)?,
                name: row.organization_name,
            },
            role: row
                .role
                .map(Role::try_from)
                .transpose()
                .map_err(invalid_row)?,
        })
    }
}

struct Selection<'a> {
    /// Whose role is read
    person: &'a str,
    /// Also the projects in which the person has no role
    everyone: bool,
    project: Option<&'a str>,
}

impl PgProjectRepository<'_> {
    async fn select(&mut self, selection: Selection<'_>) -> Result<Vec<Project>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            ProjectRow,
            r#"
            SELECT p.id, p.uid, p.name, o.id AS organization_id, o.name AS organization_name, held.role
            FROM directory.projects p
            JOIN directory.organizations o ON o.id = p.organization_id
            CROSS JOIN LATERAL directory.role_on(p.id, $1) AS held (role)
            WHERE ($2 OR held.role IS NOT NULL) AND ($3::text IS NULL OR p.id = $3)
            ORDER BY p.name COLLATE "und-x-icu", p.id
            "#,
            selection.person,
            selection.everyone,
            selection.project,
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .into_iter()
        .map(Project::try_from)
        .collect()
    }
}

struct RemovedRole {
    id: String,
    name: String,
    role: String,
}

impl PgProjectRepository<'_> {
    async fn take_role(
        &mut self,
        project: &Identifier,
        holder: Holder<'_>,
    ) -> Result<Option<Role>, CoreError> {
        let mut tx = self.tx.lock().await;
        let project = project.as_str();
        let role = match holder {
            Holder::Person(person) => {
                sqlx::query_scalar!(
                    r#"
                    DELETE FROM directory.project_people WHERE project_id = $1 AND person_id = $2
                    RETURNING role
                    "#,
                    project,
                    person.as_str(),
                )
                .fetch_optional(&mut ***tx)
                .await
            }
            Holder::Team(team) => {
                sqlx::query_scalar!(
                    r#"
                    DELETE FROM directory.project_teams WHERE project_id = $1 AND team_id = $2
                    RETURNING role
                    "#,
                    project,
                    team.as_str(),
                )
                .fetch_optional(&mut ***tx)
                .await
            }
        };
        role.map_err(map_sqlx_error)?
            .map(Role::try_from)
            .transpose()
            .map_err(invalid_row)
    }
}

impl ProjectRepository for PgProjectRepository<'_> {
    async fn list(&mut self, caller: &Caller) -> Result<Vec<Project>, CoreError> {
        self.select(Selection {
            person: caller.person.id.as_str(),
            everyone: caller.infra,
            project: None,
        })
        .await
    }

    async fn find(
        &mut self,
        project: &Identifier,
        person: &PersonId,
    ) -> Result<Option<Project>, CoreError> {
        let found = self
            .select(Selection {
                person: person.as_str(),
                everyone: true,
                project: Some(project.as_str()),
            })
            .await?;
        Ok(found.into_iter().next())
    }

    async fn every(&mut self) -> Result<Vec<Project>, CoreError> {
        self.select(Selection {
            person: "",
            everyone: true,
            project: None,
        })
        .await
    }

    async fn lock(&mut self, project: &Identifier) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            "SELECT id FROM directory.projects WHERE id = $1 FOR UPDATE",
            project.as_str(),
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .map(|_| ())
        .ok_or(CoreError::NotFound)
    }

    async fn lock_team_roles(&mut self, project: &Identifier) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            "SELECT team_id FROM directory.project_teams WHERE project_id = $1 ORDER BY team_id FOR SHARE",
            project.as_str(),
        )
        .fetch_all(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }

    async fn delete(&mut self, project: &Identifier) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        let project = project.as_str();
        sqlx::query!(
            "DELETE FROM directory.project_people WHERE project_id = $1",
            project
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        sqlx::query!(
            "DELETE FROM directory.project_teams WHERE project_id = $1",
            project
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        sqlx::query!("DELETE FROM directory.projects WHERE id = $1", project)
            .execute(&mut ***tx)
            .await
            .map(|_| ())
            .map_err(map_sqlx_error)
    }

    async fn teams(&mut self, project: &Project) -> Result<Vec<(Team, Role)>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            SELECT t.id, t.name, p.role
            FROM directory.project_teams p
            JOIN directory.teams t ON t.id = p.team_id
            WHERE p.project_id = $1
            ORDER BY t.name COLLATE "und-x-icu", t.id
            "#,
            project.id.as_str(),
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .into_iter()
        .map(|row| {
            let team = Team {
                id: Identifier::try_from(row.id).map_err(invalid_row)?,
                name: row.name,
                organization: project.organization.clone(),
            };
            Ok((team, Role::try_from(row.role).map_err(invalid_row)?))
        })
        .collect()
    }

    async fn people(&mut self, project: &Identifier) -> Result<Vec<(Person, Role)>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            SELECT who.id, who.name, p.role
            FROM directory.project_people p
            JOIN directory.people who ON who.id = p.person_id
            WHERE p.project_id = $1
            ORDER BY who.name COLLATE "und-x-icu", who.id
            "#,
            project.as_str(),
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .into_iter()
        .map(|row| {
            let person = Person {
                id: PersonId::try_from(row.id).map_err(invalid_row)?,
                name: row.name,
            };
            Ok((person, Role::try_from(row.role).map_err(invalid_row)?))
        })
        .collect()
    }

    async fn set_role(
        &mut self,
        project: &Identifier,
        holder: Holder<'_>,
        role: Option<Role>,
    ) -> Result<Option<Role>, CoreError> {
        let before = self.take_role(project, holder).await?;
        let Some(role) = role else {
            return Ok(before);
        };
        let mut tx = self.tx.lock().await;
        let query = match holder {
            Holder::Person(person) => sqlx::query!(
                "INSERT INTO directory.project_people (project_id, person_id, role) VALUES ($1, $2, $3)",
                project.as_str(),
                person.as_str(),
                role.as_str(),
            ),
            Holder::Team(team) => sqlx::query!(
                "INSERT INTO directory.project_teams (project_id, team_id, role) VALUES ($1, $2, $3)",
                project.as_str(),
                team.as_str(),
                role.as_str(),
            ),
        };
        query
            .execute(&mut ***tx)
            .await
            .map(|_| before)
            .map_err(map_sqlx_error)
    }

    async fn remove_roles(
        &mut self,
        organization: &Identifier,
        holder: Holder<'_>,
    ) -> Result<Vec<(ProjectRef, Role)>, CoreError> {
        let mut tx = self.tx.lock().await;
        let organization = organization.as_str();
        let rows = match holder {
            Holder::Person(person) => {
                sqlx::query_as!(
                    RemovedRole,
                    r#"
                    DELETE FROM directory.project_people held
                    USING directory.projects p
                    WHERE p.id = held.project_id AND p.organization_id = $1 AND held.person_id = $2
                    RETURNING p.id, p.name, held.role
                    "#,
                    organization,
                    person.as_str(),
                )
                .fetch_all(&mut ***tx)
                .await
            }
            Holder::Team(team) => {
                sqlx::query_as!(
                    RemovedRole,
                    r#"
                    DELETE FROM directory.project_teams held
                    USING directory.projects p
                    WHERE p.id = held.project_id AND p.organization_id = $1 AND held.team_id = $2
                    RETURNING p.id, p.name, held.role
                    "#,
                    organization,
                    team.as_str(),
                )
                .fetch_all(&mut ***tx)
                .await
            }
        };
        let mut rows = rows.map_err(map_sqlx_error)?;
        rows.sort_by(|a, b| a.id.cmp(&b.id));
        rows.into_iter()
            .map(|row| {
                let project = ProjectRef {
                    id: Identifier::try_from(row.id).map_err(invalid_row)?,
                    name: row.name,
                };
                Ok((project, Role::try_from(row.role).map_err(invalid_row)?))
            })
            .collect()
    }

    async fn exists_in(&mut self, organization: &Identifier) -> Result<bool, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM directory.projects WHERE organization_id = $1) AS "found!""#,
            organization.as_str(),
        )
        .fetch_one(&mut ***tx)
        .await
        .map_err(map_sqlx_error)
    }

    async fn insert(&mut self, creation: &PendingCreation) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            INSERT INTO directory.projects (id, uid, organization_id, name) VALUES ($1, $2, $3, $4)
            "#,
            creation.project.id.as_str(),
            creation.id,
            creation.organization.id.as_str(),
            creation.project.name,
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }
}
