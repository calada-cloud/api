use std::collections::HashMap;

use calada_common::CoreError;

use super::{PeopleSearch, Person, PersonId};

pub trait PersonRepository: Send {
    /// Also marks the person as signed in, the first time.
    fn save(&mut self, person: &Person) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn find(
        &mut self,
        person: &PersonId,
    ) -> impl Future<Output = Result<Option<Person>, CoreError>> + Send;

    fn names(
        &mut self,
        ids: &[String],
    ) -> impl Future<Output = Result<HashMap<String, String>, CoreError>> + Send;

    fn owns_a_team_or_an_organization(
        &mut self,
        person: &PersonId,
    ) -> impl Future<Output = Result<bool, CoreError>> + Send;

    /// The first 50 who have signed in, sorted by name.
    fn search(
        &mut self,
        search: &PeopleSearch,
    ) -> impl Future<Output = Result<Vec<Person>, CoreError>> + Send;
}
