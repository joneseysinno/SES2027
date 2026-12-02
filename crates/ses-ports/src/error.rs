use crate::graph::GraphError;

pub type SesResult<T> = Result<T, SesError>;

/// The error every suite service returns. Each variant maps to one HTTP status.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SesError {
    #[error("not found: {0}")]
    NotFound(String),
    #[error("forbidden: {0}")]
    Forbidden(String),
    #[error("unauthorized: {0}")]
    Unauthorized(String),
    #[error("invalid: {0}")]
    Invalid(String),
    #[error("conflict: {0}")]
    Conflict(String),
    #[error("internal error: {0}")]
    Internal(String),
}

impl SesError {
    pub fn status(&self) -> u16 {
        match self {
            SesError::NotFound(_) => 404,
            SesError::Forbidden(_) => 403,
            SesError::Unauthorized(_) => 401,
            SesError::Invalid(_) => 400,
            SesError::Conflict(_) => 409,
            SesError::Internal(_) => 500,
        }
    }

    /// The message without the variant prefix, for display to a user.
    pub fn message(&self) -> &str {
        match self {
            SesError::NotFound(m)
            | SesError::Forbidden(m)
            | SesError::Unauthorized(m)
            | SesError::Invalid(m)
            | SesError::Conflict(m)
            | SesError::Internal(m) => m,
        }
    }
}

impl From<GraphError> for SesError {
    fn from(e: GraphError) -> Self {
        match e {
            GraphError::Invalid(m) => SesError::Invalid(m),
            GraphError::Capacity(m) => SesError::Conflict(m),
            GraphError::Stale(m) => SesError::Conflict(m),
            other => SesError::Internal(other.to_string()),
        }
    }
}

#[cfg(feature = "server")]
impl axum::response::IntoResponse for SesError {
    fn into_response(self) -> axum::response::Response {
        use axum::http::StatusCode;
        let status =
            StatusCode::from_u16(self.status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        if matches!(self, SesError::Internal(_)) {
            // Details stay in the server log; callers get a generic message.
            eprintln!("internal error: {}", self.message());
            let body = serde_json::json!({ "error": "internal server error" });
            return (status, axum::Json(body)).into_response();
        }
        let body = serde_json::json!({ "error": self.message() });
        (status, axum::Json(body)).into_response()
    }
}
