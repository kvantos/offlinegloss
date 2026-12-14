//! Model selection, memory check, loading with progress, and Ctrl-C handling for
//! `translate`, `explain` and `eval` (specs/002-local-llm research R10, contracts/cli.md).

use std::io::IsTerminal;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use clap::Args;
use indicatif::{ProgressBar, ProgressStyle};
use offlinegloss_core::cancel::CancelFlag;
use offlinegloss_core::lang::Lang;
use offlinegloss_core::llm::catalog::ModelCatalog;
use offlinegloss_core::llm::memory::{self, Fit};
use offlinegloss_core::llm::registry::{self, InstalledModel, ModelChoice, ModelStatus};
use offlinegloss_core::llm::{LlmEngine, LlmError, PromptFormat, fmt_bytes};
use offlinegloss_core::sysmem::{self, DeviceClass};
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

/// The model for a translation from `from` to `to` (specs/007-model-choices data-model.md
/// §3); fallback notes go to stderr.
pub fn choose_translate(
    ctx: &Ctx,
    args: &EngineArgs,
    from: Option<Lang>,
    to: Option<Lang>,
) -> CliResult<ModelChoice> {
    let catalog = offlinegloss_remote::catalog_fetch::local_model_catalog(&ctx.paths).catalog;
    let c = registry::choose_translate(
        &ctx.db()?,
        &ctx.paths,
        &ctx.settings,
        &catalog,
        args.model.as_deref(),
        from,
        to,
    )?;
    Ok(c)
}

/// The general model for an explanation (data-model.md §3).
pub fn choose_explain(
    ctx: &Ctx,
    args: &EngineArgs,
    word_lang: Option<Lang>,
) -> CliResult<ModelChoice> {
    let c = registry::choose_explain(
        &ctx.db()?,
        &ctx.paths,
        &ctx.settings,
        args.model.as_deref(),
        word_lang,
    )?;
    print_notes(&c);
    Ok(c)
}

/// ` (zh)` after a model id chosen by a language rule, else nothing.
pub fn reason_suffix(c: &ModelChoice) -> String {
    match c.reason {
        registry::ChoiceReason::Lang(l) => format!(" ({l})"),
        _ => String::new(),
    }
}

/// Fallback notes of a choice, on stderr.
pub fn print_notes(c: &ModelChoice) {
    for n in &c.notes {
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

/// Context length: 1024 for `lang_tag` models (007 research R1), else config
/// `model.context`, else the device class default.
pub fn context_len(ctx: &Ctx, model: &InstalledModel) -> u32 {
    if model.meta.prompt_format == PromptFormat::LangTag {
        return offlinegloss_core::llm::translate::SEQ2SEQ_CONTEXT;
    }
    match ctx.settings.model.context {
        0 => DeviceClass::current().default_context(),
        n => n,
    }
}

/// FR-008: estimate, compare with available memory, warn or refuse.
fn memory_check(ctx: &Ctx, args: &EngineArgs, model: &InstalledModel, n_ctx: u32) -> CliResult<()> {
    let catalog = offlinegloss_remote::catalog_fetch::local_model_catalog(&ctx.paths).catalog;
    let need = memory::estimate(model, Some(&catalog), n_ctx);
    let available = sysmem::available_memory();
    match memory::check(need, available) {
        Fit::Ok => Ok(()),
        Fit::Warn => {
            eprintln!(
                "warning: memory is tight: '{}' needs about {}, {} available.",
                model.id,
                fmt_bytes(need),
                fmt_bytes(available)
            );
            if !args.force_load
                && !ctx.out.json
                && std::io::stdin().is_terminal()
                && std::io::stderr().is_terminal()
                && !crate::cmd::confirm("Load it anyway?")
            {
                return Err(CliError::Core(CoreError::Cancelled));
            }
            Ok(())
        }
        Fit::Refuse if args.force_load => {
            eprintln!(
                "warning: loading '{}' although it needs about {} and only {} is available \
                 (--force-load).",
                model.id,
                fmt_bytes(need),
                fmt_bytes(available)
            );
            Ok(())
        }
        Fit::Refuse => Err(CliError::Llm(LlmError::InsufficientMemory {
            need,
            available,
            hint: Some(smaller_model_hint(&catalog, model, available)),
        })),
    }
}

fn smaller_model_hint(catalog: &ModelCatalog, model: &InstalledModel, available: u64) -> String {
    let fits = catalog
        .models
        .iter()
        .filter(|m| m.id != model.id && memory::check(m.mem_required, available) == Fit::Ok)
        .min_by_key(|m| m.mem_required);
    match fits {
        Some(m) => format!(
            "Close other programs, or use a smaller model such as '{}' ({}); \
             `--force-load` loads anyway",
            m.id,
            fmt_bytes(m.mem_required)
        ),
        None => "Close other programs or use a smaller model; `--force-load` loads anyway".into(),
    }
}

/// Loads `model` (memory check, progress on stderr, cancellable).
pub fn load(
    ctx: &Ctx,
    args: &EngineArgs,
    model: &InstalledModel,
    cancel: &CancelFlag,
) -> CliResult<Box<dyn LlmEngine>> {
    let n_ctx = context_len(ctx, model);
    memory_check(ctx, args, model, n_ctx)?;
    let threads = sysmem::threads(args.threads.unwrap_or(ctx.settings.model.threads));
    let mut progress = LoadProgress::new(ctx, &model.id);
    let result = load_engine(
        ctx,
        model,
        n_ctx,
        threads,
        &mut |p| progress.update(p),
        cancel,
    );
    progress.finish();
    result.map_err(CliError::from)
}

#[allow(unused_variables)]
fn load_engine(
    ctx: &Ctx,
    model: &InstalledModel,
    n_ctx: u32,
    threads: u32,
    progress: &mut dyn FnMut(f32),
    cancel: &CancelFlag,
) -> Result<Box<dyn LlmEngine>, LlmError> {
    if let Some(engine) = offlinegloss_core::llm::test_engine_from_env(
        &model.id,
        model.meta.prompt_format,
        n_ctx,
        progress,
        cancel,
    ) {
        return engine;
    }
    #[cfg(feature = "local")]
    {
        let opts = offlinegloss_llama::engine::LoadOptions {
            path: model.file_path(&ctx.paths),
            model_id: model.id.clone(),
            name: model.name.clone(),
            n_ctx,
            threads,
            prompt_format: model.meta.prompt_format,
        };
        Ok(Box::new(offlinegloss_llama::engine::LlamaEngine::load(
            opts, progress, cancel,
        )?))
    }
    #[cfg(not(feature = "local"))]
    Err(LlmError::ModelNeeded(
        "this build of offlinegloss has no local model support (built without the `local` \
         feature)"
            .into(),
    ))
}

/// Load progress on stderr: a bar on terminals, one line otherwise, nothing with --json.
struct LoadProgress {
    bar: Option<ProgressBar>,
}

impl LoadProgress {
    fn new(ctx: &Ctx, id: &str) -> Self {
        if ctx.out.json {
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
