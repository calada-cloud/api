use calada_common::CoreError;
use calada_macros::repository;

use crate::{
    domain::{
        identifier::Identifier,
        organization::{OrganizationRole, ports::OrganizationRepository},
        person::{Caller, PersonId},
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
}
