use std::collections::HashMap;

use calada_common::CoreError;

use super::{Person, PersonId};

pub trait PersonRepository: Send {
    /// Also marks the person as signed in, the first time.
    fn save(&mut self, person: &Person) -> impl Future<Output = Result<(), CoreError>> + Send;

    /// The name is the identity when nobody has it.
    fn named(
        &mut self,
        person: &PersonId,
    ) -> impl Future<Output = Result<Person, CoreError>> + Send;

    fn names(
        &mut self,
        ids: &[String],
    ) -> impl Future<Output = Result<HashMap<String, String>, CoreError>> + Send;
}
