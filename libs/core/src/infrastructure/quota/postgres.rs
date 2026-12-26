use calada_common::CoreError;
use calada_macros::repository;

use crate::{
    domain::{
        identifier::Identifier,
        quota::{Rule, RuleMode, TeamLimits, ports::QuotaRepository},
        resources::{RESOURCE_KINDS, Resources},
    },
    infrastructure::postgres::{SharedTx, invalid_row, map_sqlx_error},
};

#[repository(domain = Quota, backend = Postgres)]
pub struct PgQuotaRepository<'tx> {
    tx: SharedTx<'tx>,
}

impl PgQuotaRepository<'_> {
    async fn wait_at_most_5_seconds(&mut self) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!("SET LOCAL lock_timeout = '5s'")
            .execute(&mut ***tx)
            .await
            .map(|_| ())
            .map_err(map_sqlx_error)
    }
}

impl QuotaRepository for PgQuotaRepository<'_> {
    async fn lock(&mut self, team: &Identifier) -> Result<TeamLimits, CoreError> {
        self.wait_at_most_5_seconds().await?;
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            "SELECT 1 AS locked FROM quotas.limits WHERE team_id = $1 FOR UPDATE",
            team.as_str(),
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .ok_or(CoreError::NotFound)?;
        drop(tx);
        Ok(TeamLimits {
            quota: self.limit(team).await?,
            database_maximum: self.rule(team).await?.applied_maximum(),
        })
    }

    async fn lock_every_limit(&mut self) -> Result<(), CoreError> {
        self.wait_at_most_5_seconds().await?;
        let mut tx = self.tx.lock().await;
        // The creations lock the row of their team, which this mode lets them do.
        sqlx::query!("LOCK TABLE quotas.limits IN SHARE ROW EXCLUSIVE MODE")
            .execute(&mut ***tx)
            .await
            .map(|_| ())
            .map_err(map_sqlx_error)
    }

    async fn lock_organization(
        &mut self,
        organization: &Identifier,
    ) -> Result<Resources, CoreError> {
        self.wait_at_most_5_seconds().await?;
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            Resources,
            r#"
            SELECT cpu_millicores, memory_mib, storage_mib FROM quotas.organization_limits
            WHERE organization_id = $1 FOR UPDATE
            "#,
            organization.as_str(),
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .ok_or(CoreError::NotFound)
    }

    async fn lock_every_organization_limit(&mut self) -> Result<Resources, CoreError> {
        self.wait_at_most_5_seconds().await?;
        let mut tx = self.tx.lock().await;
        sqlx::query!("LOCK TABLE quotas.organization_limits IN SHARE ROW EXCLUSIVE MODE")
            .execute(&mut ***tx)
            .await
            .map_err(map_sqlx_error)?;
        let every = sqlx::query_as!(
            Resources,
            "SELECT cpu_millicores, memory_mib, storage_mib FROM quotas.organization_limits"
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        Ok(every
            .into_iter()
            .fold(Resources::default(), Resources::plus))
    }

    async fn given(&mut self, organization: &Identifier) -> Result<Resources, CoreError> {
        let mut tx = self.tx.lock().await;
        let limits = sqlx::query_as!(
            Resources,
            r#"
            SELECT l.cpu_millicores AS "cpu_millicores!", l.memory_mib AS "memory_mib!",
                   l.storage_mib AS "storage_mib!"
            FROM quotas.limits l
            JOIN directory.teams t ON t.id = l.team_id
            WHERE t.organization_id = $1
            UNION ALL
            SELECT cpu_millicores, memory_mib, storage_mib
            FROM provisioning.pending_creations
            WHERE organization_id = $1
            "#,
            organization.as_str(),
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        Ok(limits
            .into_iter()
            .fold(Resources::default(), Resources::plus))
    }

    async fn organization_limit(
        &mut self,
        organization: &Identifier,
    ) -> Result<Resources, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            Resources,
            r#"
            SELECT cpu_millicores, memory_mib, storage_mib FROM quotas.organization_limits
            WHERE organization_id = $1
            "#,
            organization.as_str(),
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .ok_or_else(|| invalid_row(format!("the organization {organization} has no quota")))
    }

    async fn set_organization_limit(
        &mut self,
        organization: &Identifier,
        limit: Resources,
    ) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            UPDATE quotas.organization_limits
            SET cpu_millicores = $2, memory_mib = $3, storage_mib = $4
            WHERE organization_id = $1
            "#,
            organization.as_str(),
            limit.cpu_millicores,
            limit.memory_mib,
            limit.storage_mib,
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }

    async fn open_organization(&mut self, organization: &Identifier) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            INSERT INTO quotas.organization_limits
                (organization_id, cpu_millicores, memory_mib, storage_mib)
            VALUES ($1, 0, 0, 0)
            "#,
            organization.as_str(),
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }

    async fn delete_organization_limit(
        &mut self,
        organization: &Identifier,
    ) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            "DELETE FROM quotas.organization_limits WHERE organization_id = $1",
            organization.as_str(),
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }

    async fn delete_team(&mut self, team: &Identifier) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!("DELETE FROM quotas.rules WHERE team_id = $1", team.as_str())
            .execute(&mut ***tx)
            .await
            .map_err(map_sqlx_error)?;
        sqlx::query!(
            "DELETE FROM quotas.limits WHERE team_id = $1",
            team.as_str()
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }

    async fn limit(&mut self, team: &Identifier) -> Result<Resources, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            Resources,
            "SELECT cpu_millicores, memory_mib, storage_mib FROM quotas.limits WHERE team_id = $1",
            team.as_str(),
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .ok_or_else(|| invalid_row(format!("the team {team} has no quota")))
    }

    async fn set_limit(&mut self, team: &Identifier, limit: Resources) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            INSERT INTO quotas.limits (team_id, cpu_millicores, memory_mib, storage_mib)
            VALUES ($1, $2, $3, $4)
            ON CONFLICT (team_id) DO UPDATE SET cpu_millicores = excluded.cpu_millicores,
                memory_mib = excluded.memory_mib, storage_mib = excluded.storage_mib
            "#,
            team.as_str(),
            limit.cpu_millicores,
            limit.memory_mib,
            limit.storage_mib,
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }

    async fn rule(&mut self, team: &Identifier) -> Result<Rule, CoreError> {
        let mut tx = self.tx.lock().await;
        let rule = sqlx::query!(
            r#"
            SELECT mode, maximum_resource, maximum_amount FROM quotas.rules
            WHERE team_id = $1 AND service_kind = 'database'
            "#,
            team.as_str(),
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        let Some(rule) = rule else {
            return Ok(Rule::default());
        };
        let kind = RESOURCE_KINDS
            .into_iter()
            .find(|kind| kind.as_str() == rule.maximum_resource)
            .ok_or_else(|| invalid_row(rule.maximum_resource))?;
        Ok(Rule {
            mode: RuleMode::try_from(rule.mode.as_str()).map_err(invalid_row)?,
            maximum: (kind, rule.maximum_amount),
        })
    }

    async fn set_rule(&mut self, team: &Identifier, rule: Rule) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        let (kind, amount) = rule.maximum;
        sqlx::query!(
            r#"
            INSERT INTO quotas.rules (team_id, service_kind, mode, maximum_resource, maximum_amount)
            VALUES ($1, 'database', $2, $3, $4)
            ON CONFLICT (team_id, service_kind) DO UPDATE SET mode = excluded.mode,
                maximum_resource = excluded.maximum_resource, maximum_amount = excluded.maximum_amount
            "#,
            team.as_str(),
            rule.mode.as_str(),
            kind.as_str(),
            amount,
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }
}
