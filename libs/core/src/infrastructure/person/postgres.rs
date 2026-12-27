use std::collections::HashMap;

use calada_common::CoreError;
use calada_macros::repository;

use crate::{
    domain::person::{Person, PersonId, ports::PersonRepository},
    infrastructure::postgres::{SharedTx, map_sqlx_error},
};

#[repository(domain = Person, backend = Postgres)]
pub struct PgPersonRepository<'tx> {
    tx: SharedTx<'tx>,
}

impl PersonRepository for PgPersonRepository<'_> {
    async fn save(&mut self, person: &Person) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            INSERT INTO directory.people (id, name, signed_in_at) VALUES ($1, $2, now())
            ON CONFLICT (id) DO UPDATE
            SET name = excluded.name, signed_in_at = coalesce(people.signed_in_at, excluded.signed_in_at)
            WHERE people.name <> excluded.name OR people.signed_in_at IS NULL
            "#,
            person.id.as_str(),
            person.name,
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }

    async fn named(&mut self, person: &PersonId) -> Result<Person, CoreError> {
        let mut tx = self.tx.lock().await;
        let found = sqlx::query_scalar!(
            "SELECT name FROM directory.people WHERE id = $1",
            person.as_str(),
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        Ok(Person {
            id: person.clone(),
            name: found.unwrap_or_else(|| person.to_string()),
        })
    }

    async fn names(&mut self, ids: &[String]) -> Result<HashMap<String, String>, CoreError> {
        let mut tx = self.tx.lock().await;
        let people = sqlx::query!(
            "SELECT id, name FROM directory.people WHERE id = ANY ($1)",
            ids
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        Ok(people.into_iter().map(|row| (row.id, row.name)).collect())
    }
}
