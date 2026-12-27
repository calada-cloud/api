use calada_common::CoreError;
use calada_macros::repository;
use jiff::Timestamp;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    domain::{
        audit::{
            AuditEntry, AuditOutcome,
            ports::{AuditRepository, AuditScope, Period, Selection},
            reading::{
                AuditFilter, AuditRecord, AuditSummary, BeneficiaryRecord, FacetValue, Facets,
                Named, OutcomeCount, ServiceRecord,
            },
        },
        identifier::Identifier,
        service::access::Beneficiary,
    },
    infrastructure::postgres::{SharedTx, invalid_row, map_sqlx_error},
};

#[repository(domain = Audit, backend = Postgres)]
pub struct PgAuditRepository<'tx> {
    tx: SharedTx<'tx>,
}

struct EntryRow {
    id: Uuid,
    at: i64,
    actor_id: String,
    actor_name: String,
    action: String,
    outcome: String,
    organization_id: Option<String>,
    organization_name: Option<String>,
    team_id: Option<String>,
    team_name: Option<String>,
    project_id: Option<String>,
    project_name: Option<String>,
    service_kind: Option<String>,
    service_name: Option<String>,
    beneficiary_kind: Option<String>,
    beneficiary_id: Option<String>,
    beneficiary_name: Option<String>,
    member_id: Option<String>,
    member_name: Option<String>,
    changes: Value,
    error: Option<Value>,
}

fn named(id: Option<String>, name: Option<String>) -> Option<Named> {
    id.zip(name).map(|(id, name)| Named { id, name })
}

impl TryFrom<EntryRow> for AuditRecord {
    type Error = CoreError;

    fn try_from(row: EntryRow) -> Result<Self, Self::Error> {
        let service = row.service_kind.zip(row.service_name);
        let beneficiary = named(row.beneficiary_id, row.beneficiary_name);
        Ok(Self {
            id: row.id,
            at: Timestamp::from_microsecond(row.at).map_err(invalid_row)?,
            actor: Named {
                id: row.actor_id,
                name: row.actor_name,
            },
            action: row.action,
            outcome: row.outcome,
            organization: named(row.organization_id, row.organization_name),
            team: named(row.team_id, row.team_name),
            project: named(row.project_id, row.project_name),
            service: service.map(|(kind, name)| ServiceRecord { kind, name }),
            beneficiary: row
                .beneficiary_kind
                .zip(beneficiary)
                .map(|(kind, who)| BeneficiaryRecord { kind, who }),
            member: named(row.member_id, row.member_name),
            changes: serde_json::from_value(row.changes).map_err(invalid_row)?,
            error: row.error,
        })
    }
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
                 beneficiary_kind, beneficiary_id, beneficiary_name, organization_id, organization_name,
                 member_id, member_name)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11,
                    CASE WHEN $12::text IS NOT NULL THEN 'database' END, $12, $13, $14, $15, $16, $17,
                    $18, $19)
            "#,
            entry.id,
            entry.actor.id.as_str(),
            entry.actor.name,
            entry.action.as_str(),
            outcome,
            entry.team.map(|team| team.id.as_str()),
            entry.team.map(|team| team.name.as_str()),
            entry.project.map(|project| project.id.as_str()),
            entry.project.map(|project| project.name.as_str()),
            changes,
            error,
            entry.database,
            beneficiary.map(|beneficiary| beneficiary.kind().as_str()),
            beneficiary.map(Beneficiary::id),
            entry.beneficiary.map(|found| found.name),
            entry.organization.map(|organization| organization.id.as_str()),
            entry.organization.map(|organization| organization.name.as_str()),
            entry.member.map(|member| member.id.as_str()),
            entry.member.map(|member| member.name.as_str()),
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

    async fn now(&mut self) -> Result<Timestamp, CoreError> {
        let mut tx = self.tx.lock().await;
        let now = sqlx::query_scalar!(
            r#"SELECT (extract(epoch FROM clock_timestamp()) * 1000000)::bigint AS "now!""#
        )
        .fetch_one(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        Timestamp::from_microsecond(now).map_err(invalid_row)
    }

    async fn list(&mut self, selection: Selection<'_>) -> Result<Vec<AuditRecord>, CoreError> {
        let mut tx = self.tx.lock().await;
        let filter = selection.filter;
        sqlx::query_as!(
            EntryRow,
            r#"
            SELECT id, (extract(epoch FROM at) * 1000000)::bigint AS "at!", actor_id, actor_name,
                   action, outcome, organization_id, organization_name, team_id, team_name, project_id,
                   project_name, service_kind, service_name, beneficiary_kind, beneficiary_id,
                   beneficiary_name, member_id, member_name, changes, error
            FROM audit.entries
            WHERE at >= 'epoch'::timestamptz + $1::bigint * INTERVAL '1 microsecond'
              AND (at, id) < ('epoch'::timestamptz + $2::bigint * INTERVAL '1 microsecond', $3::uuid)
              AND ($4::text IS NULL OR project_id = $4)
              AND ($5::text IS NULL OR organization_id = $5)
              AND audit.missed_filters(entries, $6, $7, $8, $9, $10, $11, $12, $13, $14) = '{}'
            ORDER BY at DESC, id DESC
            LIMIT $15
            "#,
            selection.from.as_microsecond(),
            selection.before.at.as_microsecond(),
            selection.before.id,
            selection.scope.project().map(Identifier::as_str),
            selection.scope.organization().map(Identifier::as_str),
            &filter.words,
            &filter.outcomes as &[&str],
            &filter.errors as &[&str],
            &filter.actions as &[&str],
            &filter.organizations,
            &filter.projects,
            &filter.teams,
            &filter.actors,
            &filter.resources,
            i64::from(selection.most),
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .into_iter()
        .map(AuditRecord::try_from)
        .collect()
    }

    async fn find(&mut self, entry: Uuid) -> Result<Option<AuditRecord>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            EntryRow,
            r#"
            SELECT id, (extract(epoch FROM at) * 1000000)::bigint AS "at!", actor_id, actor_name,
                   action, outcome, organization_id, organization_name, team_id, team_name, project_id,
                   project_name, service_kind, service_name, beneficiary_kind, beneficiary_id,
                   beneficiary_name, member_id, member_name, changes, error
            FROM audit.entries WHERE id = $1
            "#,
            entry,
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .map(AuditRecord::try_from)
        .transpose()
    }

    async fn summarize(
        &mut self,
        scope: AuditScope<'_>,
        filter: &AuditFilter,
        period: Period,
    ) -> Result<AuditSummary, CoreError> {
        let mut tx = self.tx.lock().await;
        let rows = sqlx::query!(
            r#"
            WITH seen AS (
                SELECT at, actor_id, actor_name, action, outcome, organization_id, organization_name,
                       project_id, project_name, team_id, team_name,
                       error->>'code' AS error, audit.resource_id(entries) AS resource_id,
                       audit.resource_name(entries) AS resource_name,
                       audit.missed_filters(entries, $4, $5, $6, $7, $8, $9, $10, $11, $12) AS missed
                FROM audit.entries
                WHERE at >= 'epoch'::timestamptz + $1::bigint * INTERVAL '1 microsecond'
                  AND at < 'epoch'::timestamptz + $2::bigint * INTERVAL '1 microsecond'
                  AND ($13::text IS NULL OR organization_id = $13)
                  AND ($14::text IS NULL OR project_id = $14)
            ), counted AS (
                SELECT facet.kind, facet.value, count(*) AS count,
                       (array_agg(facet.name ORDER BY at DESC))[1] AS name,
                       row_number() OVER (PARTITION BY facet.kind ORDER BY count(*) DESC, facet.value) AS rank
                FROM seen CROSS JOIN LATERAL (VALUES
                    ('outcome', outcome, NULL),
                    ('error', error, NULL),
                    ('action', action, NULL),
                    ('organization', organization_id, organization_name),
                    ('project', project_id, project_name),
                    ('team', team_id, team_name),
                    ('actor', actor_id, actor_name),
                    ('resource', resource_id, resource_name)
                ) AS facet (kind, value, name)
                WHERE facet.value IS NOT NULL AND missed <@ ARRAY[facet.kind]
                GROUP BY facet.kind, facet.value
            ), parts AS (
                SELECT div((extract(epoch FROM at) * 1000000 - $1) * $3::int, $2::bigint - $1::bigint)::int AS part,
                       outcome
                FROM seen WHERE missed = '{}'
            )
            SELECT kind AS "kind!", value AS "value!", name, count AS "count!", rank AS "position!"
            FROM counted WHERE rank <= 10
            UNION ALL
            SELECT 'part', outcome, NULL, count(*), part FROM parts GROUP BY part, outcome
            ORDER BY 5
            "#,
            period.from.as_microsecond(),
            period.to.as_microsecond(),
            i32::from(period.parts),
            &filter.words,
            &filter.outcomes as &[&str],
            &filter.errors as &[&str],
            &filter.actions as &[&str],
            &filter.organizations,
            &filter.projects,
            &filter.teams,
            &filter.actors,
            &filter.resources,
            scope.organization().map(Identifier::as_str),
            scope.project().map(Identifier::as_str),
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;

        let mut timeline = vec![OutcomeCount::default(); usize::from(period.parts)];
        let mut facets = Facets::default();
        for row in rows {
            let facet = match row.kind.as_str() {
                "part" => {
                    let part = usize::try_from(row.position).map_err(invalid_row)?;
                    let part = timeline.get_mut(part);
                    part.ok_or_else(|| invalid_row("an entry outside of the period"))?
                        .add(&row.value, row.count);
                    continue;
                }
                "outcome" => {
                    facets.outcome.add(&row.value, row.count);
                    continue;
                }
                "error" => &mut facets.error,
                "action" => &mut facets.action,
                "organization" => &mut facets.organization,
                "project" => &mut facets.project,
                "team" => &mut facets.team,
                "actor" => &mut facets.actor,
                _ => &mut facets.resource,
            };
            facet.push(FacetValue {
                value: row.value,
                name: row.name,
                count: row.count,
            });
        }
        Ok(AuditSummary {
            from: period.from,
            to: period.to,
            timeline,
            facets,
        })
    }
}
