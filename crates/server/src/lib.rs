//! OfflineGloss home server (feature 003): the HTTP API v1 and the MCP tools over one
//! [`offlinegloss_core::backend::Backend`], plus the Ollama engine.
//!
//! Prompts, dictionaries and output checks stay in `offlinegloss-core`; this crate only
//! carries requests to them (research R1).

pub mod log;
pub mod mcp;
pub mod ollama;
pub mod ops;
pub mod queued;
pub mod routes;
pub mod sse;
pub mod token;
pub mod worker;

use std::future::Future;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use offlinegloss_core::backend::{
    Backend, DefaultLoader, EngineLoader, LocalBackend, LocalOptions, MemoryNotice,
};
use offlinegloss_core::llm::catalog::ModelCatalog;
use offlinegloss_core::llm::fmt_bytes;
use offlinegloss_core::paths::Paths;
use offlinegloss_core::settings::{ServerEngine, Settings};
use offlinegloss_core::write::WriteSettings;
use tokio::net::TcpListener;

pub use log::RequestLog;
pub use routes::{AppState, Auth, router};
pub use worker::{Worker, WorkerConfig};

/// How long `run` waits for open requests after a stop signal (FR-009).
pub const SHUTDOWN_GRACE: Duration = Duration::from_secs(5);

/// What `serve` was asked to do (data-model.md §1 `server.listen`,
/// `server.queue_wait_secs`).
#[derive(Clone)]
pub struct ServerConfig {
    pub listen: Vec<SocketAddr>,
    pub auth: Auth,
    pub worker: WorkerConfig,
    pub log: RequestLog,
    /// `[write]`: limits and categories of the writing check.
    pub write: WriteSettings,
}

#[derive(Debug, thiserror::Error)]
pub enum ServerError {
    #[error("cannot listen on {addr}: {reason}")]
    Bind { addr: SocketAddr, reason: String },
    #[error("{0}")]
    NoAuth(String),
}

/// A bound server, ready to [`Server::run`].
pub struct Server {
    listeners: Vec<TcpListener>,
    state: AppState,
}

impl Server {
    /// Binds every listen address and starts the generation worker for `backend`.
    pub async fn bind(
        config: ServerConfig,
        backend: Arc<dyn Backend>,
        paths: Paths,
    ) -> Result<Self, ServerError> {
        if matches!(config.auth, Auth::None) {
            token::check_no_auth(&config.listen).map_err(ServerError::NoAuth)?;
        }
        let mut listeners = Vec::new();
        for &addr in &config.listen {
            let l = TcpListener::bind(addr)
                .await
                .map_err(|e| ServerError::Bind {
                    addr,
                    reason: match e.kind() {
                        std::io::ErrorKind::AddrInUse => "address in use".into(),
                        _ => e.to_string(),
                    },
                })?;
            listeners.push(l);
        }
        let state = AppState {
            worker: Worker::start(backend, config.worker),
            paths,
            auth: config.auth,
            log: config.log,
            write: config.write,
        };
        Ok(Self { listeners, state })
    }

    /// The bound addresses (with the real port when `:0` was asked for).
    pub fn local_addrs(&self) -> Vec<SocketAddr> {
        self.listeners
            .iter()
            .filter_map(|l| l.local_addr().ok())
            .collect()
    }

    pub fn state(&self) -> &AppState {
        &self.state
    }

    /// Serves until `shutdown` completes, then stops taking requests, ends running
    /// generations with an `error` event and returns within [`SHUTDOWN_GRACE`] (FR-009).
    pub async fn run(self, shutdown: impl Future<Output = ()>) {
        let app = router(self.state.clone());
        let (stop_tx, stop_rx) = tokio::sync::watch::channel(false);
        let mut tasks = tokio::task::JoinSet::new();
        for l in self.listeners {
            let mut rx = stop_rx.clone();
            let serve = axum::serve(l, app.clone()).with_graceful_shutdown(async move {
                let _ = rx.wait_for(|stop| *stop).await;
            });
            tasks.spawn(async move {
                let _ = serve.await;
            });
        }
        shutdown.await;
        self.state.worker.shutdown();
        let _ = stop_tx.send(true);
        let _ = tokio::time::timeout(SHUTDOWN_GRACE, async {
            while tasks.join_next().await.is_some() {}
        })
        .await;
        tasks.abort_all();
    }
}

/// Binds and serves until `shutdown` (see [`Server`]).
pub async fn run(
    config: ServerConfig,
    backend: Arc<dyn Backend>,
    paths: Paths,
    shutdown: impl Future<Output = ()>,
) -> Result<(), ServerError> {
    Server::bind(config, backend, paths)
        .await?
        .run(shutdown)
        .await;
    Ok(())
}

/// Completes on Ctrl-C or, on Unix, SIGTERM.
pub async fn stop_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        match signal(SignalKind::terminate()) {
            Ok(mut term) => {
                tokio::select! {
                    () = ctrl_c => {}
                    _ = term.recv() => {}
                }
            }
            Err(_) => ctrl_c.await,
        }
    }
    #[cfg(not(unix))]
    ctrl_c.await;
}

/// The engine `serve` runs on (data-model.md §1 `server.engine`) and warnings to show at
/// startup (Ollama not running, a model missing). An error means the settings cannot work
/// (Ollama without a model): a usage error.
pub fn backend(
    paths: Paths,
    settings: Settings,
    catalog: ModelCatalog,
) -> Result<(Arc<dyn Backend>, Vec<String>), String> {
    match settings.server.engine {
        ServerEngine::Local => Ok((
            Arc::new(local_backend(paths, settings, catalog)),
            Vec::new(),
        )),
        ServerEngine::Ollama => {
            let b = ollama::OllamaBackend::new(paths, settings)?;
            let warnings = b.check();
            Ok((Arc::new(b), warnings))
        }
    }
}

/// The machine's own models for the server: like the CLI's, but a tight memory fit is
/// loaded with a warning on stderr instead of a question (nobody is there to answer).
pub fn local_backend(paths: Paths, settings: Settings, catalog: ModelCatalog) -> LocalBackend {
    let options = LocalOptions {
        threads: None,
        force_load: false,
        on_memory: Box::new(|n| {
            if let MemoryNotice::Tight {
                model,
                need,
                available,
            } = n
            {
                log::stderr_line(format_args!(
                    "warning: memory is tight: '{model}' needs about {}, {} available; \
                     loading it anyway",
                    fmt_bytes(need),
                    fmt_bytes(available)
                ));
            }
            true
        }),
    };
    LocalBackend::new(
        paths,
        settings,
        catalog,
        Box::new(DefaultLoader::new(llama_loader())),
        options,
    )
}

#[cfg(feature = "local")]
fn llama_loader() -> Option<Box<dyn EngineLoader>> {
    Some(Box::new(offlinegloss_llama::LlamaLoader))
}

#[cfg(not(feature = "local"))]
fn llama_loader() -> Option<Box<dyn EngineLoader>> {
    None
}
