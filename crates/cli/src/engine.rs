//! The local backend with the CLI's memory prompts, load progress and Ctrl-C handling for
//! `translate`, `explain` and `eval` (specs/002-local-llm research R10, contracts/cli.md;
//! model choice and loading live in `offlinegloss_core::backend`, specs/003 research R2).

use std::io::IsTerminal;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use clap::Args;
use indicatif::{ProgressBar, ProgressStyle};
use offlinegloss_core::api::{LoadState, StreamEvent};
use offlinegloss_core::backend::{
    Backend, DefaultLoader, EngineLoader, LocalBackend, LocalOptions, MemoryNotice,
};
use offlinegloss_core::cancel::CancelFlag;
use offlinegloss_core::llm::registry::{self, InstalledModel, ModelStatus};
use offlinegloss_core::llm::{LlmError, fmt_bytes};
use offlinegloss_core::{CoreError, paths};
use offlinegloss_remote::RemoteBackend;

use crate::cmd::Ctx;
use crate::output::{CliError, CliResult};

/// Options shared by `translate`, `explain` and `eval`.
#[derive(Debug, Clone, Default, Args)]
pub struct EngineArgs {
    /// Use this installed model instead of the active one
    #[arg(long, value_name = "ID")]
    pub model: Option<String>,
    /// Load even if the memory check refuses (prints the estimate first)
    #[arg(long)]
    pub force_load: bool,
    /// CPU threads (default: model.threads or physical cores)
    #[arg(long, value_name = "N")]
    pub threads: Option<u32>,
}

pub use offlinegloss_core::llm::registry::INSTALL_HINT;

/// Where `translate` and `explain` run (specs/003-home-server contracts/cli.md
/// "translate / explain with a server").
#[derive(Debug, Clone, Args)]
pub struct RemoteArgs {
    /// Run on this OfflineGloss server (default: remote.url)
    #[arg(long, value_name = "URL", conflicts_with = "local")]
    pub server: Option<String>,
    /// The server's access token (default: remote.token)
    #[arg(
        long,
        value_name = "TOKEN",
        conflicts_with = "local",
        allow_hyphen_values = true
    )]
    pub token: Option<String>,
    /// Use this machine's models even when a server is set
    #[arg(long)]
    pub local: bool,
}

/// The backend a command uses: this machine's models or a server.
pub enum Selected {
    Local(Box<LocalBackend>),
    Remote(RemoteBackend),
}

impl Selected {
    pub fn backend(&self) -> &dyn Backend {
        match self {
            Selected::Local(b) => b.as_ref(),
            Selected::Remote(b) => b,
        }
    }

    pub fn local(&self) -> Option<&LocalBackend> {
        match self {
            Selected::Local(b) => Some(b),
            Selected::Remote(_) => None,
        }
    }

    /// `host:port` of the server; `None` for local requests.
    pub fn server(&self) -> Option<&str> {
        match self {
            Selected::Local(_) => None,
            Selected::Remote(b) => Some(b.host_port()),
        }
    }

    /// ` @ host:port` after a model id in headers, or nothing.
    pub fn at(&self) -> String {
        self.server()
            .map_or_else(String::new, |s| format!(" @ {s}"))
    }

    /// The model this process has loaded (local only).
    pub fn loaded_model(&self) -> Option<String> {
        self.local().and_then(|b| b.loaded_model())
    }

    /// The backend, shared.
    pub fn into_shared(self) -> std::sync::Arc<dyn Backend> {
        match self {
            Selected::Local(b) => std::sync::Arc::new(*b),
            Selected::Remote(b) => std::sync::Arc::new(b),
        }
    }

    /// Whether `e` means the server could not be reached.
    pub fn unreachable(&self, e: &LlmError) -> bool {
        matches!(self, Selected::Remote(_)) && offlinegloss_remote::backend::is_unreachable(e)
    }
}

/// Chooses the backend (data-model.md §1 remote.url, remote.token): `--local` > `--server`
/// / `--token` > `remote.*` > this machine. The configured token goes only to the
/// configured server. Local-only flags are refused with a server; plain `http://` to
/// another machine prints one warning.
pub fn select(ctx: &Ctx, engine: &EngineArgs, remote: &RemoteArgs) -> CliResult<Selected> {
    select_with(ctx, engine, remote, || backend(ctx, engine))
}

/// [`select`] with this machine's backend made by `local` (`offlinegloss mcp` has no
/// terminal to ask memory questions on).
pub fn select_with(
    ctx: &Ctx,
    engine: &EngineArgs,
    remote: &RemoteArgs,
    local: impl FnOnce() -> LocalBackend,
) -> CliResult<Selected> {
    if remote.local {
        return Ok(Selected::Local(Box::new(local())));
    }
    let configured = ctx.settings.remote.url.as_deref().filter(|u| !u.is_empty());
    let Some(url) = remote.server.as_deref().or(configured) else {
        if remote.token.is_some() {
            return Err(CliError::Usage(
                "--token needs a server: give --server <URL> or set remote.url".into(),
            ));
        }
        return Ok(Selected::Local(Box::new(local())));
    };
    let same = |a: &str, b: &str| a.trim_end_matches('/') == b.trim_end_matches('/');
    let token = remote.token.clone().or_else(|| {
        configured
            .is_some_and(|c| same(c, url))
            .then(|| ctx.settings.remote.token.clone())
            .flatten()
    });
    for (set, flag) in [
        (engine.force_load, "--force-load"),
        (engine.threads.is_some(), "--threads"),
    ] {
        if set {
            return Err(CliError::Usage(format!(
                "{flag} applies to this machine's models only; it cannot be used with a server \
                 (add --local to run here)"
            )));
        }
    }
    let b =
        RemoteBackend::new(url, token.as_deref()).map_err(|e| CliError::Usage(e.to_string()))?;
    if b.unencrypted() {
        crate::errln!(
            "warning: the connection to {} is not encrypted; the token and your text can be \
             read on the network (see docs/server.md)",
            b.host_port()
                .rsplit_once(':')
                .map_or(b.host_port(), |(h, _)| h)
        );
    }
    Ok(Selected::Remote(b))
}

/// The machine's own models as a backend (specs/003-home-server research R2), with the
/// CLI's memory prompts: a tight fit asks on terminals unless `--force-load` or `--json`.
pub fn backend(ctx: &Ctx, args: &EngineArgs) -> LocalBackend {
    let catalog = offlinegloss_remote::catalog_fetch::local_model_catalog(&ctx.paths).catalog;
    let json = ctx.out.json;
    let force = args.force_load;
    let options = LocalOptions {
        threads: args.threads,
        force_load: args.force_load,
        on_memory: Box::new(move |n| match n {
            MemoryNotice::Tight {
                model,
                need,
                available,
            } => {
                crate::errln!(
                    "warning: memory is tight: '{model}' needs about {}, {} available.",
                    fmt_bytes(need),
                    fmt_bytes(available)
                );
                force
                    || json
                    || !std::io::stdin().is_terminal()
                    || !std::io::stderr().is_terminal()
                    || crate::cmd::confirm("Load it anyway?")
            }
            MemoryNotice::Forced {
                model,
                need,
                available,
            } => {
                crate::errln!(
                    "warning: loading '{model}' although it needs about {} and only {} is \
                     available (--force-load).",
                    fmt_bytes(need),
                    fmt_bytes(available)
                );
                true
            }
        }),
    };
    LocalBackend::new(
        ctx.paths.clone(),
        ctx.settings.clone(),
        catalog,
        Box::new(DefaultLoader::new(local_loader())),
        options,
    )
}

#[cfg(feature = "local")]
fn local_loader() -> Option<Box<dyn EngineLoader>> {
    Some(Box::new(offlinegloss_llama::LlamaLoader))
}

#[cfg(not(feature = "local"))]
fn local_loader() -> Option<Box<dyn EngineLoader>> {
    None
}

/// Context length of `model` under the current settings (see
/// [`offlinegloss_core::backend::local::context_len`]).
pub fn context_len(ctx: &Ctx, model: &InstalledModel) -> u32 {
    offlinegloss_core::backend::local::context_len(&ctx.settings, model)
}

/// ` (zh)` after a model id chosen by a language rule (`model_reason` `lang:zh`), else
/// nothing.
pub fn reason_suffix(model_reason: &str) -> String {
    match model_reason.strip_prefix("lang:") {
        Some(l) => format!(" ({l})"),
        None => String::new(),
    }
}

/// Fallback notes of a choice, on stderr.
pub fn print_notes(notes: &[String]) {
    for n in notes {
        crate::errln!("note: {n}");
    }
}

/// The model to use: `--model`, else the active one (config `model.active`).
pub fn select_model(ctx: &Ctx, args: &EngineArgs, what: &str) -> CliResult<InstalledModel> {
    let db = ctx.db()?;
    let model = match &args.model {
        Some(id) => registry::get(&db, id)?.ok_or_else(|| {
            CliError::Core(CoreError::NotFound(format!(
                "model '{id}' is not installed (see `offlinegloss model list`)"
            )))
        })?,
        None => registry::active(&db, &ctx.settings)?.ok_or_else(|| {
            CliError::Llm(LlmError::ModelNeeded(format!(
                "{what} needs a language model: {INSTALL_HINT}."
            )))
        })?,
    };
    if let ModelStatus::Broken(reason) = registry::status(&model, &ctx.paths, None) {
        return Err(CliError::Core(CoreError::invalid_data(
            model.file_path(&ctx.paths),
            format!(
                "model '{}' is broken: {reason}; reinstall it or choose another one with \
                 `offlinegloss model use <ID>`",
                model.id
            ),
        )));
    }
    Ok(model)
}

/// Shows `status` events as load progress on stderr (a bar on terminals, one line
/// otherwise, nothing with `--json`).
pub struct LoadView {
    json: bool,
    progress: Option<LoadProgress>,
}

impl LoadView {
    pub fn new(ctx: &Ctx) -> Self {
        Self {
            json: ctx.out.json,
            progress: None,
        }
    }

    /// Handles a `status` event; other events are ignored.
    pub fn on_event(&mut self, ev: &StreamEvent) {
        let StreamEvent::Status(s) = ev else { return };
        match s.state {
            LoadState::Loading => {
                let p = self
                    .progress
                    .get_or_insert_with(|| LoadProgress::new(self.json, &s.model));
                if let Some(f) = s.progress {
                    p.update(f);
                }
            }
            _ => self.finish(),
        }
    }

    /// Clears the bar (also after a failed or cancelled load).
    pub fn finish(&mut self) {
        if let Some(p) = self.progress.take() {
            p.finish();
        }
    }
}

/// Load progress on stderr: a bar on terminals, one line otherwise, nothing with --json.
struct LoadProgress {
    bar: Option<ProgressBar>,
}

impl LoadProgress {
    fn new(json: bool, id: &str) -> Self {
        if json {
            return Self { bar: None };
        }
        if !std::io::stderr().is_terminal() {
            crate::errln!("Loading {id}…");
            return Self { bar: None };
        }
        let b = ProgressBar::new(100);
        b.set_style(
            ProgressStyle::with_template("Loading {msg} [{bar:30}] {percent}%")
                .expect("valid template")
                .progress_chars("=> "),
        );
        b.set_message(id.to_owned());
        Self { bar: Some(b) }
    }

    fn update(&mut self, p: f32) {
        if let Some(b) = &self.bar {
            b.set_position((p.clamp(0.0, 1.0) * 100.0) as u64);
        }
    }

    fn finish(&self) {
        if let Some(b) = &self.bar {
            b.finish_and_clear();
        }
    }
}

/// Spinner on stderr while a model works (terminals only).
pub struct Spinner(Option<ProgressBar>);

impl Spinner {
    pub fn start(ctx: &Ctx, message: impl Into<std::borrow::Cow<'static, str>>) -> Self {
        if ctx.out.json || !std::io::stderr().is_terminal() {
            return Self(None);
        }
        let b = ProgressBar::new_spinner();
        b.set_style(
            ProgressStyle::with_template("{spinner} {msg} {elapsed}").expect("valid template"),
        );
        b.set_message(message);
        b.enable_steady_tick(std::time::Duration::from_millis(120));
        Self(Some(b))
    }

    pub fn stop(&self) {
        if let Some(b) = &self.0 {
            b.finish_and_clear();
        }
    }
}

/// Ctrl-C handling (research R10): while `busy`, the first Ctrl-C sets the cancel flag and
/// a second one exits at once with 130; when idle (waiting for input in an interactive
/// session) Ctrl-C exits.
#[derive(Clone)]
pub struct Interrupt {
    pub cancel: CancelFlag,
    busy: Arc<AtomicBool>,
}

impl Interrupt {
    /// Installs the handler; `busy` is the initial state.
    pub fn install(busy: bool) -> Self {
        let me = Self {
            cancel: CancelFlag::new(),
            busy: Arc::new(AtomicBool::new(busy)),
        };
        let handler = me.clone();
        std::thread::Builder::new()
            .name("ctrl-c".into())
            .spawn(move || {
                let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                else {
                    return;
                };
                rt.block_on(async {
                    while tokio::signal::ctrl_c().await.is_ok() {
                        if handler.busy.load(Ordering::SeqCst) && !handler.cancel.is_cancelled() {
                            handler.cancel.cancel();
                        } else {
                            crate::errln!();
                            std::process::exit(i32::from(crate::output::exit::CANCELLED));
                        }
                    }
                });
            })
            .expect("spawn Ctrl-C thread");
        me
    }

    pub fn set_busy(&self, busy: bool) {
        if busy {
            self.cancel.reset();
        }
        self.busy.store(busy, Ordering::SeqCst);
    }
}

/// Config file path (for `model.active` updates).
pub fn config_file() -> CliResult<std::path::PathBuf> {
    Ok(paths::config_file()?)
}
