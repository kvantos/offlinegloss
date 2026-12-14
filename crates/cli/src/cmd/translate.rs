//! `translate` (specs/002-local-llm contracts/cli.md `translate`).

use std::io::{BufRead, IsTerminal, Read, Write};
use std::time::{Duration, Instant};

use clap::Args;
use offlinegloss_core::lang::Lang;
use offlinegloss_core::llm::prompt::PROMPT_VERSION;
use offlinegloss_core::llm::registry::{ChoiceReason, ModelChoice};
use offlinegloss_core::llm::translate::{self, TranslateRequest, Translation};
use offlinegloss_core::llm::{LlmEngine, service};
use offlinegloss_core::sysmem::DeviceClass;
use offlinegloss_core::userdata::ai_history::{AiKind, NewAiItem};
use serde_json::json;

use super::Ctx;
use crate::engine::{self, EngineArgs, Interrupt};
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

/// The model for `req` (specs/007-model-choices data-model.md §3).
fn choose(ctx: &Ctx, args: &TranslateArgs, req: &TranslateRequest) -> CliResult<ModelChoice> {
    let (source, _) = translate::source_lang(&req.text, req.from)?;
    engine::choose_translate(ctx, &args.engine, Some(source), Some(req.to))
}

fn one_shot(ctx: &Ctx, args: &TranslateArgs, text: &str) -> CliResult {
    let req = plan(ctx, text, args.from, args.to)?;
    let interrupt = Interrupt::install(true);
    let choice = choose(ctx, args, &req)?;
    engine::print_notes(&choice);
    let engine = engine::load(ctx, &args.engine, &choice.model, &interrupt.cancel)?;
    let started = Instant::now();
    let t = run_one(ctx, engine.as_ref(), &choice, &req, &interrupt)?;
    record(ctx, &req, &t);
    finish(ctx, &t, choice.reason, started.elapsed())
}

/// Translates one request, streaming to stdout unless `--json`.
fn run_one(
    ctx: &Ctx,
    engine: &dyn LlmEngine,
    choice: &ModelChoice,
    req: &TranslateRequest,
    interrupt: &Interrupt,
) -> CliResult<Translation> {
    let (source, _) = translate::source_lang(&req.text, req.from)?;
    if !ctx.out.json {
        eprintln!(
            "{source} → {} · {}{}",
            req.to,
            engine.model_info().id,
            engine::reason_suffix(choice)
        );
    }
    let json = ctx.out.json;
    let max_part = DeviceClass::current().max_part_tokens();
    let t = service::translate(engine, req, max_part, &interrupt.cancel, &mut |chunk| {
        if !json {
            crate::out!("{chunk}");
        }
    })?;
    if !json {
        crate::outln!();
        let _ = std::io::stdout().flush();
    }
    Ok(t)
}

/// Saves a completed translation in the history (FR-025).
fn record(ctx: &Ctx, req: &TranslateRequest, t: &Translation) {
    if t.cancelled {
        return;
    }
    super::history::record_ai(
        ctx,
        &NewAiItem {
            kind: AiKind::Translate,
            input: &req.text,
            context: None,
            source_lang: t.from.as_str(),
            target_lang: t.to.as_str(),
            result: &t.text,
            model_id: &t.model_id,
            prompt_version: PROMPT_VERSION,
        },
    );
}

fn finish(ctx: &Ctx, t: &Translation, reason: ChoiceReason, elapsed: Duration) -> CliResult {
    if t.cancelled {
        if ctx.out.json {
            return Err(CliError::Core(offlinegloss_core::CoreError::Cancelled));
        }
        eprintln!("[cancelled]");
        return Ok(exit::CANCELLED);
    }
    if ctx.out.json {
        ctx.out.print_json(&json!({
            "text": t.text, "from": t.from, "to": t.to, "detected": t.detected,
            "model": t.model_id, "model_reason": reason.as_str(), "parts": t.parts,
            "ms": elapsed.as_millis() as u64,
        }));
    }
    Ok(exit::OK)
}

/// `translate -i`: one request per line; `:to`, `:from`, `:unload`, `:quit`.
fn interactive(ctx: &Ctx, args: &TranslateArgs) -> CliResult {
    let interrupt = Interrupt::install(false);
    // The usual model, for the greeting; each request resolves its own (data-model.md §3).
    let usual = engine::choose_translate(ctx, &args.engine, args.from, args.to)?;
    let mut to = args.to;
    let mut from = args.from;
    let mut loaded: Option<(String, Box<dyn LlmEngine>)> = None;
    let tty = std::io::stdin().is_terminal();
    if tty {
        eprintln!(
            "Interactive translation with {}. One text per line; :to <lang>, :from <lang>|auto, \
             :unload, :quit.",
            usual.model.id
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
            eprint!("> ");
            let _ = std::io::stderr().flush();
        }
        prompt = true;
        let next = match (idle, loaded.is_some()) {
            (Some(limit), true) => match rx.recv_timeout(limit) {
                Ok(l) => Some(l),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    loaded = None;
                    eprintln!(
                        "{}Model unloaded after {} s without a request.",
                        if tty { "\n" } else { "" },
                        limit.as_secs()
                    );
                    if tty {
                        eprint!("> ");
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
                "unload" => {
                    if loaded.take().is_some() {
                        eprintln!("Model unloaded.");
                    }
                }
                "to" => match arg.parse::<Lang>() {
                    Ok(l) => to = Some(l),
                    Err(e) => eprintln!("error: {e}"),
                },
                "from" if arg == "auto" => from = None,
                "from" => match arg.parse::<Lang>() {
                    Ok(l) => from = Some(l),
                    Err(e) => eprintln!("error: {e}"),
                },
                _ => eprintln!("error: unknown command :{name} (use :to, :from, :unload, :quit)"),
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
        let choice = match choose(ctx, args, &req) {
            Ok(c) => c,
            Err(e) => {
                ctx.out.error(&e);
                continue;
            }
        };
        interrupt.set_busy(true);
        if loaded
            .as_ref()
            .is_some_and(|(id, _)| *id != choice.model.id)
        {
            // One model at a time: free the previous one first (FR-019).
            loaded = None;
            eprintln!("loading {} ({})…", choice.model.id, choice.reason.as_str());
        }
        if loaded.is_none() {
            engine::print_notes(&choice);
            match engine::load(ctx, &args.engine, &choice.model, &interrupt.cancel) {
                Ok(e) => loaded = Some((choice.model.id.clone(), e)),
                Err(e) if e.code() == "cancelled" => {
                    interrupt.set_busy(false);
                    eprintln!("[cancelled]");
                    continue;
                }
                Err(e) => return Err(e),
            }
        }
        let engine = loaded
            .as_ref()
            .map(|(_, e)| e.as_ref())
            .expect("loaded above");
        let started = Instant::now();
        let result = run_one(ctx, engine, &choice, &req, &interrupt);
        interrupt.set_busy(false);
        match result {
            Ok(t) => {
                record(ctx, &req, &t);
                finish(ctx, &t, choice.reason, started.elapsed())?;
            }
            Err(e) => ctx.out.error(&e),
        }
    }
    Ok(exit::OK)
}
