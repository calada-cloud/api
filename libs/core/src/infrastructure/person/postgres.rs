use std::collections::HashMap;

use calada_common::CoreError;
use calada_macros::repository;

use crate::{
    domain::person::{PeopleSearch, Person, PersonId, ports::PersonRepository},
    infrastructure::postgres::{SharedTx, invalid_row, map_sqlx_error},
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

    async fn find(&mut self, person: &PersonId) -> Result<Option<Person>, CoreError> {
        let mut tx = self.tx.lock().await;
        let found = sqlx::query_scalar!(
            "SELECT name FROM directory.people WHERE id = $1",
            person.as_str(),
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        Ok(found.map(|name| Person {
            id: person.clone(),
            name,
        }))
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

    async fn owns_a_team_or_an_organization(
        &mut self,
        person: &PersonId,
    ) -> Result<bool, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_scalar!(
            r#"
            SELECT EXISTS (SELECT 1 FROM directory.members WHERE person_id = $1 AND role = 'owner')
                OR EXISTS (SELECT 1 FROM directory.organization_members WHERE person_id = $1 AND role = 'owner')
                AS "owns!"
            "#,
            person.as_str(),
        )
        .fetch_one(&mut ***tx)
        .await
        .map_err(map_sqlx_error)
    }

    async fn search(&mut self, search: &PeopleSearch) -> Result<Vec<Person>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            SELECT id, name
            FROM directory.people
            WHERE signed_in_at IS NOT NULL
              AND (strpos(directory.plain(id), directory.plain($1)) > 0
                  OR strpos(directory.plain(name), directory.plain($1)) > 0)
            ORDER BY name COLLATE "und-x-icu", id
            LIMIT 50
            "#,
            search.as_str(),
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .into_iter()
        .map(|row| {
            Ok(Person {
                id: PersonId::try_from(row.id).map_err(invalid_row)?,
                name: row.name,
            })
        })
        .collect()
    }
}
