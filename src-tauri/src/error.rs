use serde::Serialize;

/// Application error. Serialized to the frontend as `{ "code": "...", "message": "..." }`
/// via serde's tag/content representation. `ErrInternal` never leaks raw details to the
/// user-facing message; the cause is logged server-side.
#[derive(Debug, thiserror::Error, Serialize)]
#[serde(tag = "code", content = "message")]
pub enum AppError {
    #[error("unauthorized")]
    ErrUnauthorized,
    #[error("forbidden")]
    ErrForbidden,
    #[error("not found: {0}")]
    ErrNotFound(String),
    #[error("validation: {0}")]
    ErrValidation(String),
    #[error("account locked: {0}")]
    ErrAccountLocked(String),
    #[error("inactive account")]
    ErrInactiveAccount,
    #[error("password change required")]
    ErrPasswordChangeRequired,
    #[error("scanner unavailable: {0}")]
    ErrScannerUnavailable(String),
    #[error("scan failed: {0}")]
    ErrScanFailed(String),
    #[error("email failed: {0}")]
    ErrEmailFailed(String),
    #[error("conflict: {0}")]
    ErrConflict(String),
    #[error("internal error: {0}")]
    ErrInternal(String),
}

pub type AppResult<T> = Result<T, AppError>;

impl AppError {
    /// Build an internal error, logging the raw cause and returning a generic message.
    pub fn internal(context: impl std::fmt::Display) -> Self {
        log::error!("internal error: {context}");
        AppError::ErrInternal("An unexpected error occurred.".into())
    }
}

impl From<rusqlite::Error> for AppError {
    fn from(e: rusqlite::Error) -> Self {
        AppError::internal(format!("sqlite: {e}"))
    }
}

impl From<r2d2::Error> for AppError {
    fn from(e: r2d2::Error) -> Self {
        AppError::internal(format!("pool: {e}"))
    }
}
