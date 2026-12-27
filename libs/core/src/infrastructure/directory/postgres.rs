use std::collections::HashSet;

use calada_common::CoreError;
use calada_macros::repository;

use crate::{
    domain::{
        directory::{
            DirectoryOrganization, DirectoryProject, DirectoryTeam,
            ports::{DirectoryRepository, IdentifierRepository},
        },
        identifier::{Identified, Identifier, Identifiers},
    },
    infrastructure::postgres::{SharedTx, invalid_row, map_sqlx_error},
};

#[repository(domain = Directory, backend = Postgres)]
pub struct PgDirectoryRepository<'tx> {
    tx: SharedTx<'tx>,
}

impl DirectoryRepository for PgDirectoryRepository<'_> {
    async fn save_organization(&mut self, entry: &DirectoryOrganization) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        let organization = entry.organization.id.as_str();
        sqlx::query!(
            r#"
            INSERT INTO directory.organizations (id, name) VALUES ($1, $2)
            ON CONFLICT (id) DO UPDATE SET name = excluded.name
            "#,
            organization,
            entry.organization.name,
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        sqlx::query!(
            r#"
            INSERT INTO quotas.organization_limits
                (organization_id, cpu_millicores, memory_mib, storage_mib)
            VALUES ($1, 0, 0, 0)
            ON CONFLICT (organization_id) DO UPDATE SET organization_id = excluded.organization_id
            "#,
            organization,
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;

        let (mut ids, mut names, mut roles) = (Vec::new(), Vec::new(), Vec::new());
        for (person, role) in &entry.members {
            ids.push(person.id.to_string());
            names.push(person.name.clone());
            roles.push(role.as_str().to_owned());
        }
        sqlx::query!(
            r#"
            INSERT INTO directory.people (id, name) SELECT * FROM unnest($1::text[], $2::text[])
            ON CONFLICT (id) DO UPDATE SET name = excluded.name
            "#,
            &ids,
            &names,
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        sqlx::query!(
            r#"
            INSERT INTO directory.organization_members (organization_id, person_id, role)
            SELECT $1, * FROM unnest($2::text[], $3::text[])
            ON CONFLICT (organization_id, person_id) DO UPDATE SET role = excluded.role
            "#,
            organization,
            &ids,
            &roles,
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        Ok(())
    }

    async fn save_organization_limit(
        &mut self,
        entry: &DirectoryOrganization,
    ) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        let fits = sqlx::query_scalar!(
            r#"
            UPDATE quotas.organization_limits AS o
            SET cpu_millicores = COALESCE($2, GREATEST(o.cpu_millicores, given.cpu_millicores)),
                memory_mib = COALESCE($3, GREATEST(o.memory_mib, given.memory_mib)),
                storage_mib = COALESCE($4, GREATEST(o.storage_mib, given.storage_mib))
            FROM (
                SELECT COALESCE(SUM(l.cpu_millicores), 0)::bigint AS cpu_millicores,
                       COALESCE(SUM(l.memory_mib), 0)::bigint AS memory_mib,
                       COALESCE(SUM(l.storage_mib), 0)::bigint AS storage_mib
                FROM quotas.limits l
                JOIN directory.projects p ON p.id = l.project_id
                WHERE p.organization_id = $1
            ) AS given
            WHERE o.organization_id = $1
            RETURNING (o.cpu_millicores >= given.cpu_millicores
                AND o.memory_mib >= given.memory_mib
                AND o.storage_mib >= given.storage_mib) AS "fits!"
            "#,
            entry.organization.id.as_str(),
            entry.quota.map(|quota| quota.cpu_millicores),
            entry.quota.map(|quota| quota.memory_mib),
            entry.quota.map(|quota| quota.storage_mib),
        )
        .fetch_one(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        if fits {
            return Ok(());
        }
        let organization = &entry.organization.id;
        Err(refusal(format!(
            "The quota of {organization} is under what its projects received."
        )))
    }

    async fn save(&mut self, entry: &DirectoryTeam) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        let team = entry.team.id.as_str();
        sqlx::query!(
            r#"
            INSERT INTO directory.organizations (id, name) VALUES ($1, $2)
            ON CONFLICT (id) DO UPDATE SET name = excluded.name
            "#,
            entry.team.organization.id.as_str(),
            entry.team.organization.name,
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        let saved = sqlx::query!(
            r#"
            INSERT INTO directory.teams (id, organization_id, name) VALUES ($1, $2, $3)
            ON CONFLICT (id) DO UPDATE SET name = excluded.name
            WHERE teams.organization_id = excluded.organization_id
            "#,
            team,
            entry.team.organization.id.as_str(),
            entry.team.name,
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        if saved.rows_affected() == 0 {
            return Err(refusal(format!(
                "The team {team} is in another organization."
            )));
        }

        let (mut ids, mut names) = (Vec::new(), Vec::new());
        for person in &entry.members {
            ids.push(person.id.to_string());
            names.push(person.name.clone());
        }
        sqlx::query!(
            r#"
            INSERT INTO directory.people (id, name) SELECT * FROM unnest($1::text[], $2::text[])
            ON CONFLICT (id) DO UPDATE SET name = excluded.name
            "#,
            &ids,
            &names,
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        sqlx::query!(
            r#"
            INSERT INTO directory.members (team_id, person_id)
            SELECT $1, person_id FROM unnest($2::text[]) AS person_id
            ON CONFLICT (team_id, person_id) DO NOTHING
            "#,
            team,
            &ids,
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;

        sqlx::query!(
            r#"
            INSERT INTO directory.organization_members (organization_id, person_id, role)
            SELECT $1, person_id, 'member' FROM unnest($2::text[]) AS person_id
            ON CONFLICT (organization_id, person_id) DO NOTHING
            "#,
            entry.team.organization.id.as_str(),
            &ids,
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;

        Ok(())
    }

    async fn save_project(
        &mut self,
        organization: &Identifier,
        project: &DirectoryProject,
    ) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        let id = &project.id;
        sqlx::query!(
            "SELECT id FROM directory.projects WHERE id = $1 AND organization_id = $2 FOR UPDATE",
            id.as_str(),
            organization.as_str(),
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .ok_or_else(|| {
            refusal(format!(
                "{organization} has no project {id}. Create it first."
            ))
        })?;
        if let Some(quota) = project.quota {
            sqlx::query!(
                r#"
                INSERT INTO quotas.limits (project_id, cpu_millicores, memory_mib, storage_mib)
                VALUES ($1, $2, $3, $4)
                ON CONFLICT (project_id) DO UPDATE SET cpu_millicores = excluded.cpu_millicores,
                    memory_mib = excluded.memory_mib, storage_mib = excluded.storage_mib
                "#,
                id.as_str(),
                quota.cpu_millicores,
                quota.memory_mib,
                quota.storage_mib,
            )
            .execute(&mut ***tx)
            .await
            .map_err(map_sqlx_error)?;
        }
        if let Some((resource, amount)) = project.database_maximum {
            sqlx::query!(
                r#"
                INSERT INTO quotas.rules (project_id, service_kind, mode, maximum_resource, maximum_amount)
                VALUES ($1, 'database', 'limited', $2, $3)
                ON CONFLICT (project_id, service_kind) DO UPDATE SET mode = excluded.mode,
                    maximum_resource = excluded.maximum_resource, maximum_amount = excluded.maximum_amount
                "#,
                id.as_str(),
                resource.as_str(),
                amount,
            )
            .execute(&mut ***tx)
            .await
            .map_err(map_sqlx_error)?;
        }
        for (team, role) in &project.teams {
            let saved = sqlx::query!(
                r#"
                INSERT INTO directory.project_teams (project_id, team_id, role)
                SELECT $1, id, $3 FROM directory.teams WHERE id = $2 AND organization_id = $4
                ON CONFLICT (project_id, team_id) DO UPDATE SET role = excluded.role
                "#,
                id.as_str(),
                team.as_str(),
                role.as_str(),
                organization.as_str(),
            )
            .execute(&mut ***tx)
            .await
            .map_err(map_sqlx_error)?;
            if saved.rows_affected() == 0 {
                return Err(refusal(format!("{organization} has no team {team}.")));
            }
        }
        for (person, role) in &project.people {
            let saved = sqlx::query!(
                r#"
                INSERT INTO directory.project_people (project_id, person_id, role)
                SELECT $1, person_id, $3 FROM directory.organization_members
                WHERE person_id = $2 AND organization_id = $4
                FOR SHARE
                ON CONFLICT (project_id, person_id) DO UPDATE SET role = excluded.role
                "#,
                id.as_str(),
                person.as_str(),
                role.as_str(),
                organization.as_str(),
            )
            .execute(&mut ***tx)
            .await
            .map_err(map_sqlx_error)?;
            if saved.rows_affected() == 0 {
                return Err(refusal(format!("{organization} has no member {person}.")));
            }
        }
        Ok(())
    }
}

fn refusal(problem: String) -> CoreError {
    CoreError::invalid("organizations", problem)
}

fn identifier(id: String) -> Result<Identifier, CoreError> {
    Identifier::try_from(id).map_err(invalid_row)
}

impl IdentifierRepository for PgDirectoryRepository<'_> {
    async fn lock_identifiers(&mut self, kind: Identified) -> Result<Identifiers, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            "SELECT pg_advisory_xact_lock(hashtext('directory.used_identifiers'))::text AS locked"
        )
        .fetch_one(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        let held = sqlx::query!(
            r#"
            SELECT id AS "id!", name AS "name!" FROM directory.organizations WHERE $1 = 'organization'
            UNION ALL
            SELECT id, name FROM directory.teams WHERE $1 = 'team'
            UNION ALL
            SELECT id, name FROM directory.projects WHERE $1 = 'project'
            UNION ALL
            SELECT project_id, project_name FROM provisioning.pending_creations
            WHERE $1 = 'project' AND service_name IS NULL
            "#,
            kind.as_str(),
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        let used = sqlx::query_scalar!(
            "SELECT id FROM directory.used_identifiers WHERE kind = $1",
            kind.as_str(),
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        Ok(Identifiers {
            held: held
                .into_iter()
                .map(|row| Ok((identifier(row.id)?, row.name)))
                .collect::<Result<_, CoreError>>()?,
            used: used
                .into_iter()
                .map(identifier)
                .collect::<Result<HashSet<_>, _>>()?,
        })
    }
}
