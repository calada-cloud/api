use calada_common::CoreError;
use calada_macros::repository;
use serde_json::json;

use crate::{
    domain::{
        audit::{AuditEntry, AuditOutcome, ports::AuditRepository},
        identifier::Identifier,
        service::access::Beneficiary,
    },
    infrastructure::postgres::{SharedTx, invalid_row, map_sqlx_error},
};

#[repository(domain = Audit, backend = Postgres)]
pub struct PgAuditRepository<'tx> {
    tx: SharedTx<'tx>,
}

impl AuditRepository for PgAuditRepository<'_> {
    async fn append(&mut self, entry: &AuditEntry<'_>) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        let (outcome, error) = match &entry.outcome {
            AuditOutcome::Allowed => ("allowed", None),
            AuditOutcome::Refused(error) => ("refused", Some(error)),
            AuditOutcome::Failed(error) => ("failed", Some(error)),
        };
        let error =
            error.map(|error| json!({"code": error.audited_code(), "details": error.details()}));
        let changes = serde_json::to_value(entry.changes).map_err(invalid_row)?;
        let beneficiary = entry.beneficiary.map(|found| found.beneficiary);
        sqlx::query!(
            r#"
            INSERT INTO audit.entries
                (id, actor_id, actor_name, action, outcome, team_id, team_name, project_id, project_name,
                 changes, error, service_kind, service_name,
                 beneficiary_kind, beneficiary_id, beneficiary_name)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11,
                    CASE WHEN $12::text IS NOT NULL THEN 'database' END, $12, $13, $14, $15)
            "#,
            entry.id,
            entry.actor.id.as_str(),
            entry.actor.name,
            entry.action.as_str(),
            outcome,
            entry.team.id.as_str(),
            entry.team.name,
            entry.project.map(|project| project.id.as_str()),
            entry.project.map(|project| project.name.as_str()),
            changes,
            error,
            entry.database.map(Identifier::as_str),
            beneficiary.map(|beneficiary| beneficiary.kind().as_str()),
            beneficiary.map(Beneficiary::id),
            entry.beneficiary.map(|found| found.name),
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }

    async fn erase_expired(&mut self) -> Result<u64, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!("DELETE FROM audit.entries WHERE at <= now() - INTERVAL '1 year'")
            .execute(&mut ***tx)
            .await
            .map(|done| done.rows_affected())
            .map_err(map_sqlx_error)
    }
}
