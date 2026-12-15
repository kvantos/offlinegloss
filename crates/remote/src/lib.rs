//! Network I/O for OfflineGloss. `offlinegloss-core` never touches the network;
//! everything that does lives here (constitution principle II).

pub mod backend;
pub mod catalog_fetch;
pub mod download;

use std::path::PathBuf;
use std::time::Duration;

use offlinegloss_core::CoreError;

pub use backend::RemoteBackend;

/// The HTTP client type used by this crate.
pub use reqwest::Client as HttpClient;

/// Errors from network operations.
#[derive(Debug, thiserror::Error)]
pub enum RemoteError {
    #[error("network error: {0}")]
    Network(String),
    #[error("server answered HTTP {status} for {url}")]
    Http { status: u16, url: String },
    #[error("I/O error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error(
        "not enough disk space to write {}: free some space and run the same command again \
         to resume the download",
        path.display()
    )]
    DiskFull { path: PathBuf },
    #[error(transparent)]
    Core(#[from] CoreError),
    #[error("cancelled")]
    Cancelled,
}

impl RemoteError {
    /// Stable code matching the CLI contract (`network`, `data`, `cancelled`, …).
    pub fn code(&self) -> &'static str {
        match self {
            RemoteError::Network(_) | RemoteError::Http { .. } => "network",
            RemoteError::Io { .. } | RemoteError::DiskFull { .. } => "data",
            RemoteError::Core(e) => e.code(),
            RemoteError::Cancelled => "cancelled",
        }
    }
}

impl From<reqwest::Error> for RemoteError {
    fn from(e: reqwest::Error) -> Self {
        // Include the source chain: reqwest's top-level message is generic.
        let mut msg = e.to_string();
        let mut src = std::error::Error::source(&e);
        while let Some(s) = src {
            msg.push_str(": ");
            msg.push_str(&s.to_string());
            src = s.source();
        }
        RemoteError::Network(msg)
    }
}

/// HTTP client with conservative timeouts and a generic user agent
/// (no user or device information is sent).
pub fn client() -> Result<reqwest::Client, RemoteError> {
    Ok(reqwest::Client::builder()
        .user_agent(concat!("offlinegloss/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(60))
        .build()?)
}
