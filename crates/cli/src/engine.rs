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
    DefaultLoader, EngineLoader, LocalBackend, LocalOptions, MemoryNotice,
};
use offlinegloss_core::cancel::CancelFlag;
use offlinegloss_core::llm::registry::{self, InstalledModel, ModelStatus};
use offlinegloss_core::llm::{LlmError, fmt_bytes};
use offlinegloss_core::{CoreError, paths};

use crate::cmd::Ctx;
use crate::output::{CliError, CliResult};

/// Options shared by `translate`, `explain` and `eval`.
#[derive(Debug, Clone, Args)]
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
                eprintln!(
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
                eprintln!(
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
        eprintln!("note: {n}");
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
            eprintln!("Loading {id}…");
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
                            eprintln!();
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
