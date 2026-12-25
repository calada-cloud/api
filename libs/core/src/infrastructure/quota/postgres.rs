use calada_common::CoreError;
use calada_macros::repository;

use crate::{
    domain::{
        identifier::Identifier,
        quota::{TeamLimits, ports::QuotaRepository},
        resources::{RESOURCE_KINDS, Resources},
    },
    infrastructure::postgres::{SharedTx, invalid_row, map_sqlx_error},
};

#[repository(domain = Quota, backend = Postgres)]
pub struct PgQuotaRepository<'tx> {
    tx: SharedTx<'tx>,
}

impl QuotaRepository for PgQuotaRepository<'_> {
    async fn lock(&mut self, team: &Identifier) -> Result<TeamLimits, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!("SET LOCAL lock_timeout = '5s'")
            .execute(&mut ***tx)
            .await
            .map_err(map_sqlx_error)?;
        let limits = sqlx::query!(
            r#"
            SELECT cpu_millicores, memory_mib, storage_mib
            FROM quotas.limits WHERE team_id = $1 FOR UPDATE
            "#,
            team.as_str(),
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .ok_or_else(|| invalid_row(format!("the team {team} has no quota")))?;
        let rule = sqlx::query!(
            r#"
            SELECT maximum_resource, maximum_amount FROM quotas.rules
            WHERE team_id = $1 AND service_kind = 'database' AND mode = 'limited'
            "#,
            team.as_str(),
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        let database_maximum = rule
            .map(|rule| {
                RESOURCE_KINDS
                    .into_iter()
                    .find(|kind| kind.as_str() == rule.maximum_resource)
                    .map(|kind| (kind, rule.maximum_amount))
                    .ok_or_else(|| invalid_row(rule.maximum_resource))
            })
            .transpose()?;
        Ok(TeamLimits {
            quota: Resources {
                cpu_millicores: limits.cpu_millicores,
                memory_mib: limits.memory_mib,
                storage_mib: limits.storage_mib,
            },
            database_maximum,
        })
    }
}
