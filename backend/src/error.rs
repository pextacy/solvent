//! Typed application errors and their HTTP rendering.
//!
//! Handlers return `Result<T, AppError>`. Client-facing messages are intentional
//! and safe; internal detail (database errors, upstream failures) is logged but
//! mapped to a generic message so we never leak storage internals to a caller.

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;

/// Every failure a handler can surface, with the status code it maps to.
#[derive(Debug, thiserror::Error)]
pub enum AppError {
    /// Input failed validation at the boundary.
    #[error("{0}")]
    BadRequest(String),

    /// Missing or invalid API key.
    #[error("unauthorized")]
    Unauthorized,

    /// Authenticated, but the key lacks the required scope or custodian binding.
    #[error("forbidden")]
    Forbidden,

    /// A requested resource does not exist.
    #[error("{0} not found")]
    NotFound(String),

    /// A conflicting state (e.g. duplicate slug, already-committed ledger).
    #[error("{0}")]
    Conflict(String),

    /// A plan quota was exceeded — the action needs a higher subscription tier.
    /// Rendered as `402 Payment Required`, the status that literally signals this.
    #[error("{0}")]
    PlanLimit(String),

    /// An upstream dependency (Stellar RPC, Horizon, the CLI) failed.
    #[error("upstream error: {0}")]
    Upstream(String),

    /// Anything unexpected; rendered to the client as a generic 500.
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}

impl AppError {
    fn status(&self) -> StatusCode {
        match self {
            AppError::BadRequest(_) => StatusCode::BAD_REQUEST,
            AppError::Unauthorized => StatusCode::UNAUTHORIZED,
            AppError::Forbidden => StatusCode::FORBIDDEN,
            AppError::NotFound(_) => StatusCode::NOT_FOUND,
            AppError::Conflict(_) => StatusCode::CONFLICT,
            AppError::PlanLimit(_) => StatusCode::PAYMENT_REQUIRED,
            AppError::Upstream(_) => StatusCode::BAD_GATEWAY,
            AppError::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let status = self.status();
        // Log full detail server-side; return a safe message to the client.
        let message = match &self {
            AppError::Internal(e) => {
                tracing::error!(error = %e, "internal error");
                "internal server error".to_string()
            }
            AppError::Upstream(e) => {
                // Log the full upstream detail (CLI/Horizon stderr, RPC errors)
                // server-side, but never leak it to the caller — return a generic
                // message so internal endpoints/identities are not exposed.
                tracing::warn!(error = %e, "upstream service error");
                "upstream service error".to_string()
            }
            _ => self.to_string(),
        };
        (status, Json(json!({ "error": message }))).into_response()
    }
}

/// Map a sqlx error to an `AppError`, translating a unique-violation into a
/// `Conflict` and everything else into an internal error.
impl From<sqlx::Error> for AppError {
    fn from(e: sqlx::Error) -> Self {
        use sqlx::error::DatabaseError;
        if let sqlx::Error::Database(db) = &e {
            if DatabaseError::is_unique_violation(db.as_ref()) {
                return AppError::Conflict("resource already exists".to_string());
            }
        }
        AppError::Internal(anyhow::Error::new(e))
    }
}

pub type AppResult<T> = Result<T, AppError>;
