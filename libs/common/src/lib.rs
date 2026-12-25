use thiserror::Error;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("unavailable: {0}")]
    Unavailable(String),

    #[error("internal error: {0}")]
    Internal(String),
}
