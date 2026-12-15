//! `translate` (specs/002-local-llm contracts/cli.md `translate`).

use std::io::{BufRead, IsTerminal, Read, Write};
use std::time::Duration;

use clap::Args;
use offlinegloss_core::api::{LoadState, StreamEvent, TranslateApiRequest, TranslateResult};
use offlinegloss_core::lang::Lang;
use offlinegloss_core::llm::LlmError;
use offlinegloss_core::llm::prompt::PROMPT_VERSION;
use offlinegloss_core::llm::translate::{self, TranslateRequest};
use offlinegloss_core::userdata::ai_history::{AiKind, NewAiItem};

use super::Ctx;
use crate::engine::{self, EngineArgs, Interrupt, RemoteArgs, Selected};
use crate::output::{CliError, CliResult, exit};

fn parse_lang(s: &str) -> Result<Lang, String> {
    s.parse()
}

#[derive(Debug, Args)]
pub struct TranslateArgs {
    /// Text to translate (default: standard input, or an interactive session on a terminal)
    pub text: Option<String>,
    /// Target language (default: translate.target)
    #[arg(long, value_parser = parse_lang, value_name = "zh|en|ru")]
    pub to: Option<Lang>,
    /// Source language (default: detected)
    #[arg(long, value_parser = parse_lang, value_name = "zh|en|ru")]
    pub from: Option<Lang>,
    /// Interactive session: one request per line, model kept loaded
    #[arg(short, long)]
    pub interactive: bool,
    #[command(flatten)]
    pub engine: EngineArgs,
    #[command(flatten)]
    pub remote: RemoteArgs,
}

pub fn run(ctx: &Ctx, args: &TranslateArgs) -> CliResult {
    let stdin_tty = std::io::stdin().is_terminal();
    if args.interactive || (args.text.is_none() && stdin_tty) {
        return interactive(ctx, args);
    }
    let text = match &args.text {
        Some(t) => t.clone(),
        None => {
            let mut s = String::new();
            std::io::stdin()
                .read_to_string(&mut s)
                .map_err(|e| CliError::Usage(format!("cannot read standard input: {e}")))?;
            s
        }
    };
    one_shot(ctx, args, &text)
}

/// Request languages, checked before any model is loaded.
fn plan(
    ctx: &Ctx,
    text: &str,
    from: Option<Lang>,
    to: Option<Lang>,
) -> CliResult<TranslateRequest> {
    translate::validate_text(text)?;
    let (source, _) = translate::source_lang(text, from)?;
    let target = translate::target_lang(to, source, ctx.settings.translate.target)?;
    Ok(TranslateRequest {
        text: text.to_owned(),
        from,
        to: target,
    })
}

/// How a request ended: translated, or cancelled during generation (the partial text was
/// shown and `[cancelled]` printed).
enum Outcome {
    Done(TranslateResult),
    Cancelled,
}

/// Errors of one request, split by phase (an interactive session goes on after the first
/// kind and ends after the second, as before the backend existed).
enum RunError {
    /// Validation or model choice: no model was touched.
    Request(CliError),
    /// Loading the model failed (memory check, load).
    Load(CliError),
    /// Generation failed.
    Generate(CliError),
}

impl RunError {
    fn into_inner(self) -> CliError {
        match self {
            RunError::Request(e) | RunError::Load(e) | RunError::Generate(e) => e,
        }
    }
}

fn one_shot(ctx: &Ctx, args: &TranslateArgs, text: &str) -> CliResult {
    let req = plan(ctx, text, args.from, args.to)?;
    let backend = engine::select(ctx, &args.engine, &args.remote)?;
    let interrupt = Interrupt::install(true);
    match run_one(ctx, &backend, args, &req, &interrupt).map_err(RunError::into_inner)? {
        Outcome::Done(t) => {
            record(ctx, &req, &t, backend.server());
            finish(ctx, &t, backend.server())
        }
        Outcome::Cancelled => cancelled(ctx),
    }
}

/// Translates one request through the backend, streaming to stdout unless `--json`. Shows
/// notes, the header and load progress around the backend's events.
fn run_one(
    ctx: &Ctx,
    backend: &Selected,
    args: &TranslateArgs,
    req: &TranslateRequest,
    interrupt: &Interrupt,
) -> Result<Outcome, RunError> {
    let (source, _) =
        translate::source_lang(&req.text, req.from).map_err(|e| RunError::Request(e.into()))?;
    let json = ctx.out.json;
    let current = backend.loaded_model();
    let mut view = engine::LoadView::new(ctx);
    // `None` until `meta`; then whether the chosen model must be loaded first.
    let mut needs_load: Option<bool> = None;
    let mut loaded = false;
    let mut got_delta = false;
    let at = backend.at();
    let mut header: Option<String> = None;
    let show_header = |header: &mut Option<String>| {
        if let Some(h) = header.take() {
            crate::errln!("{h}");
        }
    };
    let api_req = TranslateApiRequest {
        text: req.text.clone(),
        to: Some(req.to),
        from: req.from,
        model: args.engine.model.clone(),
        stream: true,
    };
    let result = backend
        .backend()
        .translate(&api_req, &interrupt.cancel, &mut |ev| {
            view.on_event(&ev);
            match ev {
                StreamEvent::Meta(m) => {
                    let load = current.as_deref() != Some(m.model.as_str());
                    if load {
                        if current.is_some() {
                            // One model at a time: the previous one is freed first (FR-019).
                            crate::errln!("loading {} ({})…", m.model, m.model_reason);
                        }
                        engine::print_notes(&m.notes);
                    }
                    needs_load = Some(load);
                    if !json {
                        header = Some(format!(
                            "{source} → {} · {}{}{at}",
                            req.to,
                            m.model,
                            engine::reason_suffix(&m.model_reason)
                        ));
                    }
                    if !load {
                        show_header(&mut header);
                    }
                }
                StreamEvent::Status(s) if s.state == LoadState::Loaded => {
                    loaded = true;
                    show_header(&mut header);
                }
                StreamEvent::Delta(d) => {
                    got_delta = true;
                    show_header(&mut header);
                    if !json {
                        crate::out!("{}", d.text);
                    }
                }
                _ => {}
            }
        });
    view.finish();
    // A server that already has the model sends no `status` before the text.
    let generating = needs_load == Some(false) || loaded || got_delta;
    if generating {
        show_header(&mut header);
    }
    match result {
        Ok(t) => {
            if !json {
                crate::outln!();
                let _ = std::io::stdout().flush();
            }
            Ok(Outcome::Done(t))
        }
        Err(LlmError::Cancelled) if generating => {
            if !json {
                crate::outln!();
                let _ = std::io::stdout().flush();
            }
            Ok(Outcome::Cancelled)
        }
        Err(e) if generating => Err(RunError::Generate(e.into())),
        Err(e) if needs_load.is_some() => Err(RunError::Load(e.into())),
        Err(e) => Err(RunError::Request(e.into())),
    }
}

/// Saves a completed translation in the history (FR-025), with the server that made it
/// (003 FR-027).
fn record(ctx: &Ctx, req: &TranslateRequest, t: &TranslateResult, server: Option<&str>) {
    super::history::record_ai(
        ctx,
        &NewAiItem {
            kind: AiKind::Translate,
            input: &req.text,
            context: None,
            source_lang: t.from.as_str(),
            target_lang: t.to.as_str(),
            result: &t.text,
            model_id: &t.model,
            prompt_version: PROMPT_VERSION,
            server,
        },
    );
}

fn finish(ctx: &Ctx, t: &TranslateResult, server: Option<&str>) -> CliResult {
    if ctx.out.json {
        ctx.out.print_json(&super::with_server(t, server));
    }
    Ok(exit::OK)
}

fn cancelled(ctx: &Ctx) -> CliResult {
    if ctx.out.json {
        return Err(CliError::Core(offlinegloss_core::CoreError::Cancelled));
    }
    crate::errln!("[cancelled]");
    Ok(exit::CANCELLED)
}

/// `translate -i`: one request per line; `:to`, `:from`, `:unload`, `:quit`.
fn interactive(ctx: &Ctx, args: &TranslateArgs) -> CliResult {
    let backend = engine::select(ctx, &args.engine, &args.remote)?;
    let interrupt = Interrupt::install(false);
    // The usual model, for the greeting; each request resolves its own (data-model.md §3).
    // A server is not asked: the session keeps it and each request says which model ran.
    let with = match &backend {
        Selected::Local(b) => b
            .choose_translate(args.engine.model.as_deref(), args.from, args.to)?
            .model
            .id
            .clone(),
        Selected::Remote(b) => format!("the server {}", b.host_port()),
    };
    let mut to = args.to;
    let mut from = args.from;
    let tty = std::io::stdin().is_terminal();
    if tty {
        crate::errln!(
            "Interactive translation with {with}. One text per line; :to <lang>, \
             :from <lang>|auto, :unload, :quit."
        );
    }
    // Lines come from a reader thread so the model can be unloaded while idle (FR-010).
    let (tx, rx) = std::sync::mpsc::channel::<std::io::Result<String>>();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let idle = match ctx.settings.model.idle_unload_secs {
        0 => None,
        n => Some(Duration::from_secs(n)),
    };
    let mut prompt = true;
    loop {
        if tty && prompt {
            crate::err!("> ");
            let _ = std::io::stderr().flush();
        }
        prompt = true;
        let next = match (idle, backend.local().filter(|b| b.loaded_model().is_some())) {
            (Some(limit), Some(local)) => match rx.recv_timeout(limit) {
                Ok(l) => Some(l),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    local.unload();
                    crate::errln!(
                        "{}Model unloaded after {} s without a request.",
                        if tty { "\n" } else { "" },
                        limit.as_secs()
                    );
                    if tty {
                        crate::err!("> ");
                        let _ = std::io::stderr().flush();
                    }
                    prompt = false;
                    continue;
                }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => None,
            },
            _ => rx.recv().ok(),
        };
        let Some(line) = next else { break };
        let line = line.map_err(|e| CliError::Usage(format!("cannot read input: {e}")))?;
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(cmd) = line.strip_prefix(':') {
            let (name, arg) = cmd
                .split_once(' ')
                .map_or((cmd, ""), |(a, b)| (a, b.trim()));
            match name {
                "quit" | "q" => break,
                "unload" => match backend.local() {
                    Some(local) => {
                        if local.unload() {
                            crate::errln!("Model unloaded.");
                        }
                    }
                    None => crate::errln!(
                        ":unload works only with this machine's models; the server releases \
                         its model by itself when idle"
                    ),
                },
                "to" => match arg.parse::<Lang>() {
                    Ok(l) => to = Some(l),
                    Err(e) => crate::errln!("error: {e}"),
                },
                "from" if arg == "auto" => from = None,
                "from" => match arg.parse::<Lang>() {
                    Ok(l) => from = Some(l),
                    Err(e) => crate::errln!("error: {e}"),
                },
                _ => {
                    crate::errln!("error: unknown command :{name} (use :to, :from, :unload, :quit)")
                }
            }
            continue;
        }
        let req = match plan(ctx, line, from, to) {
            Ok(r) => r,
            Err(e) => {
                ctx.out.error(&e);
                continue;
            }
        };
        interrupt.set_busy(true);
        let result = run_one(ctx, &backend, args, &req, &interrupt);
        interrupt.set_busy(false);
        match result {
            Ok(Outcome::Done(t)) => {
                record(ctx, &req, &t, backend.server());
                finish(ctx, &t, backend.server())?;
            }
            Ok(Outcome::Cancelled) => {
                cancelled(ctx)?;
            }
            Err(RunError::Load(e)) if e.code() == "cancelled" => crate::errln!("[cancelled]"),
            Err(RunError::Load(e)) => return Err(e),
            Err(RunError::Request(e) | RunError::Generate(e)) => ctx.out.error(&e),
        }
    }
    Ok(exit::OK)
}
