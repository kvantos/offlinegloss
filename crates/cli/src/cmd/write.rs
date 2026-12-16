//! `write`: the writing assistant (specs/008-writing-assistant contracts/cli.md). Texts
//! and findings are never stored (FR-031).

use std::io::{IsTerminal, Read};
use std::path::PathBuf;

use clap::{Args, Subcommand};
use offlinegloss_core::write::{
    self, CheckRequest, CheckResult, Profile, Speller, check_rules, rules::spelling,
};

use super::Ctx;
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
    /// Kind of text: limits and checks of an email or a document (default: write.profile;
    /// an email when the text starts with "Subject:")
    #[arg(long, value_parser = parse_profile, value_name = "email|document")]
    profile: Option<Profile>,
}

fn parse_profile(s: &str) -> Result<Profile, String> {
    s.parse()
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
    let text = read_text(&args.input)?;
    write::validate_text(&text)?;
    let req = CheckRequest {
        profile: args.profile,
        ..CheckRequest::new(text)
    };
    let speller = Speller::open(&ctx.db()?, &ctx.paths)?;
    let result = check_rules(&req, &ctx.settings.write, &speller)?;
    if ctx.out.json {
        ctx.out.print_json(&result);
    } else {
        crate::out!("{}", findings::render(&ctx.out, &req.text, &result));
    }
    notes(&result);
    Ok(exit::OK)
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
