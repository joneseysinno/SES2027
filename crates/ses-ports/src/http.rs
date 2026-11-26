//! Glue for suite routers (feature `server`).

use std::sync::Arc;

use axum::Json;

use crate::error::{SesError, SesResult};

/// Run a blocking service call off the async threads and wrap the result.
///
/// The graph is a blocking API (it waits on disk), so handlers must not call
/// it directly from an async task.
pub async fn blocking<S, T, F>(state: Arc<S>, f: F) -> Result<Json<T>, SesError>
where
    S: Send + Sync + 'static,
    T: Send + 'static,
    F: FnOnce(&S) -> SesResult<T> + Send + 'static,
{
    blocking_raw(state, f).await.map(Json)
}

/// Like [`blocking`] but returns the value itself, for non-JSON bodies.
pub async fn blocking_raw<S, T, F>(state: Arc<S>, f: F) -> Result<T, SesError>
where
    S: Send + Sync + 'static,
    T: Send + 'static,
    F: FnOnce(&S) -> SesResult<T> + Send + 'static,
{
    tokio::task::spawn_blocking(move || f(&state))
        .await
        .map_err(|e| SesError::Internal(format!("worker failed: {e}")))?
}
