use std::collections::HashMap;

use calada_common::CoreError;

use super::Person;

pub trait PersonRepository: Send {
    fn save(&mut self, person: &Person) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn names(
        &mut self,
        ids: &[String],
    ) -> impl Future<Output = Result<HashMap<String, String>, CoreError>> + Send;
}
