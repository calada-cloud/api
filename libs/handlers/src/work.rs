use calada_common::CoreError;

/// A client that hangs up must not interrupt a change half-way.
pub async fn to_the_end<T: Send + 'static>(
    change: impl Future<Output = Result<T, CoreError>> + Send + 'static,
) -> Result<T, CoreError> {
    tokio::spawn(change)
        .await
        .map_err(|error| CoreError::Internal(format!("a change stopped: {error}")))?
}
