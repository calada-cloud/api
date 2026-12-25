#![allow(clippy::unwrap_used)]

mod cluster;
mod database;

pub use cluster::{Failure, FakeCluster};
pub use database::with_database;
