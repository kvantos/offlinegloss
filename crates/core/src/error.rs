//! Error type shared by all core modules.

use std::path::PathBuf;

pub type Result<T, E = CoreError> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("I/O error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("invalid data in {path}: {reason}")]
    InvalidData { path: PathBuf, reason: String },
    #[error("integrity check failed: {0}")]
    Integrity(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("conflict: {0}")]
    Conflict(String),
    #[error("directory is not writable: {path}")]
    NotWritable { path: PathBuf },
    #[error("invalid input: {0}")]
    InvalidInput(String),
    #[error("invalid configuration: {0}")]
    Config(String),
    #[error("cancelled")]
    Cancelled,
}

impl CoreError {
    /// Stable machine-readable code, as used by the CLI JSON error document
    /// (specs/001-dictionary-lookup/contracts/cli.md).
    pub fn code(&self) -> &'static str {
        match self {
            CoreError::Io { .. }
            | CoreError::Sqlite(_)
            | CoreError::InvalidData { .. }
            | CoreError::NotWritable { .. } => "data",
            CoreError::Integrity(_) => "integrity",
            CoreError::NotFound(_) => "not_found",
            CoreError::Conflict(_) => "conflict",
            CoreError::InvalidInput(_) | CoreError::Config(_) => "usage",
            CoreError::Cancelled => "cancelled",
        }
    }

    pub(crate) fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        CoreError::Io {
            path: path.into(),
            source,
        }
    }

    /// [`CoreError::InvalidData`] for callers outside this crate.
    pub fn invalid_data(path: impl Into<PathBuf>, reason: impl Into<String>) -> Self {
        Self::invalid(path, reason)
    }

    pub(crate) fn invalid(path: impl Into<PathBuf>, reason: impl Into<String>) -> Self {
        CoreError::InvalidData {
            path: path.into(),
            reason: reason.into(),
        }
    }
}
