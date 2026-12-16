//! `write`: the writing assistant (specs/008-writing-assistant contracts/cli.md). Texts
//! and findings are never stored (FR-031).

use std::io::{IsTerminal, Read};
use std::path::PathBuf;

use clap::{Args, Subcommand};
use offlinegloss_core::CoreError;
use offlinegloss_core::api::{FindingsEvent, LoadState, StreamEvent, WordingsRequest};
use offlinegloss_core::llm::LlmError;
use offlinegloss_core::write::text::CharMap;
use offlinegloss_core::write::{
    self, Analysis, Audience, Category, CheckRequest, CheckResult, Intent, ModelError, ModelRun,
    Part, Place, Profile, Speller, analyze, check_rules, rules::spelling, wording,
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
    /// Suggest up to three other wordings for one place, with the language model. The text
    /// is not changed or stored
    Wordings(WordingsArgs),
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

/// What the text is and who reads it.
#[derive(Debug, Args)]
struct KindArgs {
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
}

#[derive(Debug, Args)]
struct CheckArgs {
    #[command(flatten)]
    input: InputArgs,
    #[command(flatten)]
    kind: KindArgs,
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

#[derive(Debug, Args)]
#[command(group(clap::ArgGroup::new("place").required(true).args(["finding", "quote"])))]
struct WordingsArgs {
    #[command(flatten)]
    input: InputArgs,
    /// Number of a finding shown by `write check` for the same text and options (without --ai)
    #[arg(long, value_name = "N")]
    finding: Option<usize>,
    /// The exact words to replace
    #[arg(long, value_name = "WORDS")]
    quote: Option<String>,
    /// What is wrong with them (default with --finding: its reason)
    #[arg(long, value_name = "WHY")]
    problem: Option<String>,
    #[command(flatten)]
    kind: KindArgs,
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
        WriteCmd::Wordings(a) => wordings(ctx, a),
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
        intent: args.kind.intent,
        audience: args.kind.audience,
        profile: args.kind.profile,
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
            let ready = is_ready(&ev, remote);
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

/// The place and the problem of `write wordings`.
fn find_place(ctx: &Ctx, args: &WordingsArgs, text: &str) -> CliResult<(Place, Option<String>)> {
    let not_found = |m: String| CliError::Core(CoreError::NotFound(m));
    if let Some(quote) = &args.quote {
        let span = analyze::Quotes::new(text)
            .find(quote)
            .into_iter()
            .next()
            .ok_or_else(|| not_found(format!("these words are not in the text: {quote}")))?;
        let map = CharMap::new(text);
        let place = Place {
            start: map.char_at(span.start),
            end: map.char_at(span.end),
            quote: text[span].to_owned(),
        };
        return Ok((place, args.problem.clone()));
    }
    let n = args.finding.unwrap_or_default();
    let req = CheckRequest {
        intent: args.kind.intent,
        audience: args.kind.audience,
        profile: args.kind.profile,
        ..CheckRequest::new(text)
    };
    let speller = Speller::open(&ctx.db()?, &ctx.paths)?;
    let found = check_rules(&req, &ctx.settings.write, &speller)?.findings;
    let Some(f) = n.checked_sub(1).and_then(|i| found.get(i)) else {
        return Err(not_found(format!(
            "there is no finding {n}: `write check` shows {} for this text; for a place the AI \
             check found, give its words with --quote",
            findings::count(found.len(), "finding")
        )));
    };
    let Some(place) = f.places.first() else {
        return Err(CliError::Usage(format!(
            "finding {n} is about the whole text, so there is no place to reword: {}",
            f.reason
        )));
    };
    let problem = args.problem.clone().unwrap_or_else(|| {
        // The rule may mean one word of the sentence, and may know a better one.
        let mut p = format!("“{}”: {}", place.quote, f.reason);
        if place.quote.split_whitespace().count() > 8 {
            p = f.reason.clone();
        }
        if let Some(s) = f.suggestions.first() {
            p.push_str(&format!(" Better: {s}"));
        }
        p.chars().take(wording::MAX_PROBLEM_CHARS).collect()
    });
    Ok((place.clone(), Some(problem)))
}

fn wordings(ctx: &Ctx, args: &WordingsArgs) -> CliResult {
    let text = read_text(&args.input)?;
    write::validate_text(&text)?;
    analyze::validate_length(&text)?;
    let (place, problem) = find_place(ctx, args, &text)?;
    let req = WordingsRequest {
        start: place.start,
        end: place.end,
        problem,
        audience: args.kind.audience,
        model: args.engine.model.clone(),
        text,
    };
    // Wrong input is refused before a model is chosen or a server asked.
    wording::place(&req.text, req.start, req.end)?;
    if let Some(p) = &req.problem {
        wording::validate_problem(p)?;
    }

    let backend = engine::select(ctx, &args.engine, &args.remote)?;
    let interrupt = Interrupt::install(true);
    let remote = backend.server().is_some();
    let mut view = LoadView::new(ctx);
    let mut spinner: Option<Spinner> = None;
    let result = backend
        .backend()
        .write_wordings(&req, &interrupt.cancel, &mut |ev| {
            view.on_event(&ev);
            if let StreamEvent::Meta(m) = &ev {
                engine::print_notes(&m.notes);
            }
            if is_ready(&ev, remote) && spinner.is_none() {
                spinner = Some(Spinner::start(ctx, "Writing…"));
            }
        });
    view.finish();
    if let Some(s) = &spinner {
        s.stop();
    }
    let result = match result {
        Err(LlmError::Cancelled) => {
            crate::errln!("[cancelled]");
            return Ok(exit::CANCELLED);
        }
        r => r?,
    };
    if ctx.out.json {
        ctx.out.print_json(&result);
        return Ok(exit::OK);
    }
    if result.suggestions.is_empty() {
        crate::outln!("no better wording found");
        return Ok(exit::OK);
    }
    // Only the wordings go to stdout.
    let quote = result.place.quote.split_whitespace().collect::<Vec<_>>();
    crate::errln!("instead of: {}", findings::visible(&quote.join(" ")));
    for s in &result.suggestions {
        crate::outln!("{}", findings::visible(s));
    }
    Ok(exit::OK)
}

/// Whether the model works now; while it loads, its own progress is shown.
fn is_ready(ev: &StreamEvent, remote: bool) -> bool {
    match ev {
        StreamEvent::Status(s) => s.state == LoadState::Loaded,
        StreamEvent::Meta(_) => remote,
        _ => true,
    }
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
