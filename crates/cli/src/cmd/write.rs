//! `write`: the writing assistant (specs/008-writing-assistant contracts/cli.md). Texts
//! and findings are never stored (FR-031).

use std::io::{IsTerminal, Read};
use std::path::PathBuf;

use clap::{Args, Subcommand};
use offlinegloss_core::api::{FindingsEvent, LoadState, StreamEvent};
use offlinegloss_core::write::{
    self, Analysis, Audience, Category, CheckRequest, CheckResult, Intent, ModelError, ModelRun,
    Part, Profile, Speller, analyze, check_rules, rules::spelling,
};

use super::Ctx;
use crate::engine::{self, EngineArgs, Interrupt, LoadView, RemoteArgs, Spinner};
use crate::output::{CliError, CliResult, exit, findings};

#[derive(Debug, Args)]
pub struct WriteArgs {
    #[command(subcommand)]
    cmd: WriteCmd,
}

#[derive(Debug, Subcommand)]
enum WriteCmd {
    /// Show what could be better in a text, with the reason for each finding. Instant and
    /// offline; the text is not changed or stored
    Check(CheckArgs),
}

/// Where the text comes from.
#[derive(Debug, Args)]
struct InputArgs {
    /// Text to check (default: standard input)
    #[arg(conflicts_with = "file")]
    text: Option<String>,
    /// Read the text from this file (plain text or Markdown)
    #[arg(long, value_name = "PATH")]
    file: Option<PathBuf>,
}

#[derive(Debug, Args)]
struct CheckArgs {
    #[command(flatten)]
    input: InputArgs,
    /// What the text is for: email, request, introduction, announcement, apology, reply,
    /// out-of-office or report (default: the model proposes one)
    #[arg(long, value_parser = parse_intent, value_name = "INTENT")]
    intent: Option<Intent>,
    /// Who reads it (default: write.audience)
    #[arg(long, value_parser = parse_audience, value_name = "co-worker|manager|external|general")]
    audience: Option<Audience>,
    /// Kind of text: limits and checks of an email or a document (default: from --intent,
    /// else write.profile; an email when the text starts with "Subject:")
    #[arg(long, value_parser = parse_profile, value_name = "email|document")]
    profile: Option<Profile>,
    /// The main message comes late on purpose
    #[arg(long)]
    indirect: bool,
    /// Also check missing parts, the main message, tone and grammar with the language model
    #[arg(long)]
    ai: bool,
    #[command(flatten)]
    engine: EngineArgs,
    #[command(flatten)]
    remote: RemoteArgs,
}

fn parse_intent(s: &str) -> Result<Intent, String> {
    s.parse()
}

fn parse_audience(s: &str) -> Result<Audience, String> {
    s.parse()
}

fn parse_profile(s: &str) -> Result<Profile, String> {
    s.parse()
}

impl CheckArgs {
    /// The first option that has no effect without `--ai`.
    fn model_option(&self) -> Option<&'static str> {
        [
            (self.engine.model.is_some(), "--model"),
            (self.engine.force_load, "--force-load"),
            (self.engine.threads.is_some(), "--threads"),
            (self.remote.server.is_some(), "--server"),
            (self.remote.token.is_some(), "--token"),
            (self.remote.local, "--local"),
        ]
        .into_iter()
        .find_map(|(given, name)| given.then_some(name))
    }
}

pub fn run(ctx: &Ctx, args: &WriteArgs) -> CliResult {
    ctx.settings.write.validate()?;
    match &args.cmd {
        WriteCmd::Check(a) => check(ctx, a),
    }
}

/// Reads the text; a byte order mark at the start is not part of it.
fn read_text(input: &InputArgs) -> CliResult<String> {
    let (bytes, from) = match (&input.text, &input.file) {
        (Some(t), _) => (t.clone().into_bytes(), "the text".to_owned()),
        (None, Some(p)) => {
            let bytes = std::fs::read(p)
                .map_err(|e| CliError::Usage(format!("cannot read {}: {e}", p.display())))?;
            (bytes, p.display().to_string())
        }
        (None, None) => {
            let mut stdin = std::io::stdin();
            if stdin.is_terminal() {
                return Err(CliError::Usage(
                    "no text: give it as an argument, with --file, or on standard input".into(),
                ));
            }
            let mut bytes = Vec::new();
            stdin
                .read_to_end(&mut bytes)
                .map_err(|e| CliError::Usage(format!("cannot read standard input: {e}")))?;
            (bytes, "standard input".to_owned())
        }
    };
    let text = String::from_utf8(bytes)
        .map_err(|_| CliError::Usage(format!("{from} is not UTF-8 text")))?;
    Ok(match text.strip_prefix('\u{feff}') {
        Some(t) => t.to_owned(),
        None => text,
    })
}

fn check(ctx: &Ctx, args: &CheckArgs) -> CliResult {
    if let Some(o) = args.model_option().filter(|_| !args.ai) {
        return Err(CliError::Usage(format!(
            "{o} is for the language model; add --ai to use one"
        )));
    }
    let text = read_text(&args.input)?;
    write::validate_text(&text)?;
    let mut req = CheckRequest {
        intent: args.intent,
        audience: args.audience,
        profile: args.profile,
        indirect: args.indirect,
        model: args.engine.model.clone(),
        ..CheckRequest::new(text)
    };
    let speller = Speller::open(&ctx.db()?, &ctx.paths)?;
    let mut result = check_rules(&req, &ctx.settings.write, &speller)?;
    if !ctx.out.json {
        crate::out!("{}", findings::render(&ctx.out, &req.text, &result));
    }
    notes(&result);
    if !args.ai {
        if ctx.out.json {
            ctx.out.print_json(&result);
        }
        return Ok(exit::OK);
    }

    // The rule findings are there whatever happens now (FR-020, FR-021).
    req.parts = vec![Part::Model];
    let before = result.findings.len();
    let outcome = analyze::validate_length(&req.text)
        .map_err(CliError::from)
        .and_then(|()| model_part(ctx, args, &req, before));
    if ctx.out.json {
        let code = match outcome {
            Ok((analysis, run)) => {
                result.add_analysis(analysis, run);
                exit::OK
            }
            Err(e) => {
                result.model = Some(ModelRun {
                    id: args.engine.model.clone().unwrap_or_default(),
                    reason: String::new(),
                    notes: Vec::new(),
                    ms: 0,
                    error: Some(ModelError {
                        code: e.code().to_owned(),
                        message: e.message(),
                    }),
                });
                e.exit_code()
            }
        };
        ctx.out.print_json(&result);
        return Ok(code);
    }
    match outcome {
        Ok((a, run)) => {
            for s in &a.skipped {
                crate::errln!("note: {} not checked: {}", s.check, s.reason);
            }
            let line = format!(
                "AI check: {} · {} s",
                findings::count(a.findings.len(), "finding"),
                run.ms.div_ceil(1000)
            );
            crate::outln!("\n{}", ctx.out.bold(&line));
            Ok(exit::OK)
        }
        Err(e) if e.code() == "cancelled" => {
            crate::errln!("[cancelled]");
            Ok(exit::CANCELLED)
        }
        Err(e) => Err(e),
    }
}

/// Runs the model part and prints what each request adds as soon as it is there. `before`:
/// rule findings already shown.
fn model_part(
    ctx: &Ctx,
    args: &CheckArgs,
    req: &CheckRequest,
    before: usize,
) -> CliResult<(Analysis, ModelRun)> {
    let backend = engine::select(ctx, &args.engine, &args.remote)?;
    let interrupt = Interrupt::install(true);
    let at = backend.at();
    let remote = backend.server().is_some();
    let mut view = LoadView::new(ctx);
    let mut header: Option<String> = None;
    let mut spinner: Option<Spinner> = None;
    let mut shown = before;
    let result = backend
        .backend()
        .write_analyze(req, &interrupt.cancel, &mut |ev| {
            view.on_event(&ev);
            if let Some(s) = spinner.take() {
                s.stop();
            }
            // While a model loads, its own progress is shown.
            let ready = match &ev {
                StreamEvent::Status(s) => s.state == LoadState::Loaded,
                StreamEvent::Meta(_) => remote,
                _ => true,
            };
            match ev {
                StreamEvent::Meta(m) => {
                    engine::print_notes(&m.notes);
                    header = Some(format!(
                        "── AI check ({}{}{at}) ──",
                        m.model,
                        engine::reason_suffix(&m.model_reason)
                    ));
                }
                StreamEvent::Findings(f) if !ctx.out.json => {
                    if let Some(h) = header.take() {
                        crate::outln!("\n{}", ctx.out.dim(&h));
                    }
                    crate::out!("{}", step(ctx, &f, shown));
                    shown += f.findings.len();
                }
                _ => {}
            }
            if ready {
                spinner = Some(Spinner::start(ctx, "Checking…"));
            }
        });
    view.finish();
    if let Some(s) = &spinner {
        s.stop();
    }
    Ok(result?)
}

/// The lines for one finished request.
fn step(ctx: &Ctx, f: &FindingsEvent, shown: usize) -> String {
    let mut s = String::new();
    if let Some(i) = f.intent {
        let name = i.as_str().replace('_', "-");
        let proposed = if f.intent_proposed == Some(true) {
            " (proposed; choose with --intent)"
        } else {
            ""
        };
        s.push_str(&format!("Intent: {name}{proposed}\n"));
    }
    if let Some(m) = f.main_message.as_ref().filter(|m| m.early) {
        s.push_str(&findings::main_message(m));
    }
    if let Some(t) = f.tone.as_ref().filter(|t| t.fits) {
        s.push_str(&format!("Tone: fits. {}\n", findings::visible(&t.reason)));
    }
    let off = |c: Category| ctx.settings.write.off.contains(&c);
    let nothing_missing = !f
        .findings
        .iter()
        .any(|f| f.category == Category::MissingPart);
    if f.check == "parts" && nothing_missing && !off(Category::MissingPart) {
        s.push_str("Parts: nothing is missing.\n");
    }
    s + &findings::rows(&ctx.out, &f.findings, shown)
}

fn notes(result: &CheckResult) {
    for s in &result.summary.skipped {
        let hint = if s.reason == spelling::NO_DICTIONARY {
            " (install one with `offlinegloss dict install wikt-en-en`)"
        } else {
            ""
        };
        crate::errln!("note: {} not checked: {}{hint}", s.check, s.reason);
    }
}
