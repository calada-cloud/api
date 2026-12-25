use calada_common::CoreError;

use super::Person;

pub trait PersonRepository: Send {
    fn save(&mut self, person: &Person) -> impl Future<Output = Result<(), CoreError>> + Send;
}
