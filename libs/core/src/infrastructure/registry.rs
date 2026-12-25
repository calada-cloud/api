//! Maps a (domain, backend) pair to its repository. Each `Pg*Repository`
//! registers itself with `#[repository(domain = X, backend = Postgres)]`, and
//! `#[transactional]` resolves `<Backend as RepoFor<domain::X>>::Repo`.

use crate::infrastructure::postgres::SharedTx;

pub mod domain {
    pub struct Audit;
    pub struct Creation;
    pub struct Directory;
    pub struct MemoryHistory;
    pub struct Organization;
    pub struct Person;
    pub struct Project;
    pub struct Quota;
    pub struct Team;
}

pub mod backend {
    pub struct Postgres;
}

pub type Backend = backend::Postgres;

pub trait RepoFor<D> {
    type Repo<'tx>;

    fn build<'tx>(tx: &SharedTx<'tx>) -> Self::Repo<'tx>;
}
