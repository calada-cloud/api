use calada_common::CoreError;
use calada_macros::transactional;

use super::CaladaUseCase;
use crate::domain::person::{Caller, Person, ports::PersonRepository};

impl CaladaUseCase {
    pub async fn sign_in(&self, person: Person) -> Result<Caller, CoreError> {
        let known = self.signed_in.read().await.get(&person.id) == Some(&person.name);
        if !known {
            self.save_person(&person).await?;
            let mut signed_in = self.signed_in.write().await;
            signed_in.insert(person.id.clone(), person.name.clone());
        }
        Ok(self.infra.identify(person))
    }

    #[transactional(person)]
    async fn save_person(&self, person: &Person) -> Result<(), CoreError> {
        person_repository.save(person).await
    }
}
