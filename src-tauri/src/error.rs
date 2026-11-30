use serde::{Serialize, Serializer};

/// Application error type. Serialized to the frontend as a plain message string.
#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("{0}")]
    Msg(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Data format error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Refused for safety: {0}")]
    Safety(String),
    #[error("Administrator privileges are required: {0}")]
    NeedsAdmin(String),
    #[error("Confirmation required: {0}")]
    ConfirmationRequired(String),
}

impl AppError {
    pub fn msg(m: impl Into<String>) -> Self {
        AppError::Msg(m.into())
    }
}

impl Serialize for AppError {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

pub type AppResult<T> = Result<T, AppError>;
