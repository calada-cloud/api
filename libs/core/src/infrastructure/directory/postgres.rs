use calada_common::CoreError;
use calada_macros::repository;

use crate::{
    domain::directory::{DirectoryOrganization, DirectoryTeam, ports::DirectoryRepository},
    infrastructure::postgres::{SharedTx, map_sqlx_error},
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
        sqlx::query!(
            r#"
            INSERT INTO directory.teams (id, organization_id, name) VALUES ($1, $2, $3)
            ON CONFLICT (id) DO UPDATE SET organization_id = excluded.organization_id, name = excluded.name
            "#,
            team,
            entry.team.organization.id.as_str(),
            entry.team.name,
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
            INSERT INTO directory.members (team_id, person_id, role)
            SELECT $1, * FROM unnest($2::text[], $3::text[])
            ON CONFLICT (team_id, person_id) DO UPDATE SET role = excluded.role
            "#,
            team,
            &ids,
            &roles,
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

        sqlx::query!(
            r#"
            INSERT INTO quotas.limits (team_id, cpu_millicores, memory_mib, storage_mib)
            VALUES ($1, $2, $3, $4)
            ON CONFLICT (team_id) DO UPDATE SET cpu_millicores = excluded.cpu_millicores,
                memory_mib = excluded.memory_mib, storage_mib = excluded.storage_mib
            "#,
            team,
            entry.quota.cpu_millicores,
            entry.quota.memory_mib,
            entry.quota.storage_mib,
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        if let Some((resource, amount)) = entry.database_maximum {
            sqlx::query!(
                r#"
                INSERT INTO quotas.rules (team_id, service_kind, mode, maximum_resource, maximum_amount)
                VALUES ($1, 'database', 'limited', $2, $3)
                ON CONFLICT (team_id, service_kind) DO UPDATE SET mode = excluded.mode,
                    maximum_resource = excluded.maximum_resource, maximum_amount = excluded.maximum_amount
                "#,
                team,
                resource.as_str(),
                amount,
            )
            .execute(&mut ***tx)
            .await
            .map_err(map_sqlx_error)?;
        }
        Ok(())
    }
}
