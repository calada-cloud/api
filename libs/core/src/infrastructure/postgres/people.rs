use calada_common::CoreError;
use sqlx::PgPool;

use super::map_sqlx_error;
use crate::domain::person::Person;

pub async fn save_person(pool: &PgPool, person: &Person) -> Result<(), CoreError> {
    sqlx::query(
        "INSERT INTO directory.people (id, name) VALUES ($1, $2)
         ON CONFLICT (id) DO UPDATE SET name = excluded.name WHERE people.name <> excluded.name",
    )
    .bind(person.id.as_str())
    .bind(&person.name)
    .execute(pool)
    .await
    .map(|_| ())
    .map_err(map_sqlx_error)
}
