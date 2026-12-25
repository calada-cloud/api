use calada_common::CoreError;
use calada_macros::repository;
use jiff::Timestamp;

use crate::{
    domain::platform::{
        history::{DAYS_KEPT, MemoryRecord, Midnight},
        ports::MemoryHistoryRepository,
    },
    infrastructure::postgres::{SharedTx, invalid_row, map_sqlx_error},
};

#[repository(domain = MemoryHistory, backend = Postgres)]
pub struct PgMemoryHistoryRepository<'tx> {
    tx: SharedTx<'tx>,
}

impl MemoryHistoryRepository for PgMemoryHistoryRepository<'_> {
    async fn record(&mut self, record: MemoryRecord) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            INSERT INTO platform.memory_history (at, used_mib) VALUES (to_timestamp($1::bigint), $2)
            ON CONFLICT (at) DO NOTHING
            "#,
            record.at.timestamp().as_second(),
            record.used_mib,
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        sqlx::query!(
            "DELETE FROM platform.memory_history WHERE at <= to_timestamp($1::bigint)",
            record.at.plus_days(-DAYS_KEPT).timestamp().as_second(),
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }

    async fn since(&mut self, first: Midnight) -> Result<Vec<MemoryRecord>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            SELECT extract(epoch FROM at)::bigint AS "at!", used_mib FROM platform.memory_history
            WHERE at >= to_timestamp($1::bigint) ORDER BY at
            "#,
            first.timestamp().as_second(),
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .into_iter()
        .map(|row| {
            let at = Timestamp::from_second(row.at).map_err(invalid_row)?;
            Ok(MemoryRecord {
                at: Midnight::before(at),
                used_mib: row.used_mib,
            })
        })
        .collect()
    }
}
