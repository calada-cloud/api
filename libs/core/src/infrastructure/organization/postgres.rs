use calada_common::CoreError;
use calada_macros::repository;

use crate::{
    domain::{
        identifier::Identifier,
        organization::{OrganizationMember, OrganizationRole, ports::OrganizationRepository},
        person::{Caller, Person, PersonId},
        team::Organization,
    },
    infrastructure::postgres::{SharedTx, invalid_row, map_sqlx_error},
};

#[repository(domain = Organization, backend = Postgres)]
pub struct PgOrganizationRepository<'tx> {
    tx: SharedTx<'tx>,
}

struct OrganizationRow {
    id: String,
    name: String,
    role: Option<String>,
}

impl TryFrom<OrganizationRow> for (Organization, Option<OrganizationRole>) {
    type Error = CoreError;

    fn try_from(row: OrganizationRow) -> Result<Self, Self::Error> {
        let organization = Organization {
            id: Identifier::try_from(row.id).map_err(invalid_row)?,
            name: row.name,
        };
        let role = row.role.map(OrganizationRole::try_from).transpose();
        Ok((organization, role.map_err(invalid_row)?))
    }
}

struct MemberRow {
    person_id: String,
    person_name: String,
    role: String,
}

impl TryFrom<MemberRow> for OrganizationMember {
    type Error = CoreError;

    fn try_from(row: MemberRow) -> Result<Self, Self::Error> {
        Ok(Self {
            person: Person {
                id: PersonId::try_from(row.person_id).map_err(invalid_row)?,
                name: row.person_name,
            },
            role: OrganizationRole::try_from(row.role).map_err(invalid_row)?,
        })
    }
}

impl OrganizationRepository for PgOrganizationRepository<'_> {
    async fn list(
        &mut self,
        caller: &Caller,
    ) -> Result<Vec<(Organization, Option<OrganizationRole>)>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            OrganizationRow,
            r#"
            SELECT o.id, o.name, m.role AS "role?"
            FROM directory.organizations o
            LEFT JOIN directory.organization_members m ON m.organization_id = o.id AND m.person_id = $1
            WHERE $2 OR m.person_id IS NOT NULL
            ORDER BY o.name COLLATE "und-x-icu", o.id
            "#,
            caller.person.id.as_str(),
            caller.infra,
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .into_iter()
        .map(TryFrom::try_from)
        .collect()
    }

    async fn find(
        &mut self,
        organization: &Identifier,
        person: &PersonId,
    ) -> Result<Option<(Organization, Option<OrganizationRole>)>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            OrganizationRow,
            r#"
            SELECT o.id, o.name, m.role AS "role?"
            FROM directory.organizations o
            LEFT JOIN directory.organization_members m ON m.organization_id = o.id AND m.person_id = $2
            WHERE o.id = $1
            "#,
            organization.as_str(),
            person.as_str(),
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .map(TryFrom::try_from)
        .transpose()
    }

    async fn insert(&mut self, organization: &Organization) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            "INSERT INTO directory.organizations (id, name) VALUES ($1, $2)",
            organization.id.as_str(),
            organization.name,
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }

    async fn rename(&mut self, organization: &Organization) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            "UPDATE directory.organizations SET name = $2 WHERE id = $1",
            organization.id.as_str(),
            organization.name,
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }

    async fn delete(&mut self, organization: &Identifier) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            "DELETE FROM directory.organization_members WHERE organization_id = $1",
            organization.as_str(),
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        sqlx::query!(
            "DELETE FROM directory.organizations WHERE id = $1",
            organization.as_str(),
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }

    async fn lock_member(
        &mut self,
        organization: &Identifier,
        person: &PersonId,
    ) -> Result<Option<OrganizationRole>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_scalar!(
            r#"
            SELECT role FROM directory.organization_members
            WHERE organization_id = $1 AND person_id = $2 FOR UPDATE
            "#,
            organization.as_str(),
            person.as_str(),
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .map(OrganizationRole::try_from)
        .transpose()
        .map_err(invalid_row)
    }

    async fn join(
        &mut self,
        organization: &Identifier,
        person: &PersonId,
    ) -> Result<bool, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            INSERT INTO directory.organization_members (organization_id, person_id, role)
            VALUES ($1, $2, 'member')
            ON CONFLICT (organization_id, person_id) DO NOTHING
            "#,
            organization.as_str(),
            person.as_str(),
        )
        .execute(&mut ***tx)
        .await
        .map(|done| done.rows_affected() > 0)
        .map_err(map_sqlx_error)
    }

    async fn set_member(
        &mut self,
        organization: &Identifier,
        person: &PersonId,
        role: OrganizationRole,
    ) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            INSERT INTO directory.organization_members (organization_id, person_id, role)
            VALUES ($1, $2, $3)
            ON CONFLICT (organization_id, person_id) DO UPDATE SET role = excluded.role
            "#,
            organization.as_str(),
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
        organization: &Identifier,
        person: &PersonId,
    ) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            "DELETE FROM directory.organization_members WHERE organization_id = $1 AND person_id = $2",
            organization.as_str(),
            person.as_str(),
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }

    async fn members(
        &mut self,
        organization: &Identifier,
    ) -> Result<Vec<OrganizationMember>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            MemberRow,
            r#"
            SELECT p.id AS person_id, p.name AS person_name, m.role
            FROM directory.organization_members m
            JOIN directory.people p ON p.id = m.person_id
            WHERE m.organization_id = $1
            ORDER BY p.name COLLATE "und-x-icu", p.id
            "#,
            organization.as_str(),
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .into_iter()
        .map(TryFrom::try_from)
        .collect()
    }
}
