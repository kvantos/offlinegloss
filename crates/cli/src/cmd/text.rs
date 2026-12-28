//! `text`: sentences and paragraphs of any text, instant and without a model
//! (specs/011-text-structure contracts/cli.md). Texts are never stored (FR-021).

use std::io::{IsTerminal, Read};
use std::path::{Path, PathBuf};

use clap::{Args, Subcommand};
use offlinegloss_core::api::{BreaksResult, HeadingInfo, ParagraphInfo};
use offlinegloss_core::backend::local::KnownWords;
use offlinegloss_core::structure::breaks::accept;
use offlinegloss_core::structure::repair::{
    Change, ChangeKind, Doubt, Known, Repair, RepairResult,
};
use offlinegloss_core::structure::{Format, Languages, ParagraphKind};
use offlinegloss_core::write::review::{Source, assume_terminal};
use offlinegloss_core::write::text::{breaks_of, structure_of};

use super::write::review::{Questions, Reply};
use super::{Ctx, confirm, print_table};
use crate::output::{CliError, CliResult, exit, findings};

#[derive(Debug, Args)]
pub struct TextArgs {
    #[command(subcommand)]
    cmd: TextCmd,
}

#[derive(Debug, Subcommand)]
enum TextCmd {
    /// List the paragraphs of a text with their numbers, for `write check --paragraph`.
    /// Works for English, Russian and Chinese; instant and offline
    Structure(StructureArgs),
    /// Put the lines and split words of raw text, such as OCR output, together. Takes out page
    /// numbers and lines without words, changes no word, and lists every change
    Repair(RepairArgs),
    /// Propose where new paragraphs could start in a text without blank lines and in paragraphs
    /// that are too long, with a reason for each place
    Breaks(BreaksArgs),
}

#[derive(Debug, Args)]
struct StructureArgs {
    #[command(flatten)]
    input: InputArgs,
}

#[derive(Debug, Args)]
struct RepairArgs {
    #[command(flatten)]
    input: InputArgs,
    #[command(flatten)]
    target: TargetArgs,
    /// List the changes with their reasons instead of the text
    #[arg(long, conflicts_with_all = ["out", "replace", "review"])]
    list: bool,
    /// Leave out these changes: ids from --list, or kinds such as move_caption
    #[arg(long, value_name = "ID|KIND", value_delimiter = ',')]
    refuse: Vec<String>,
    /// Go through the doubtful changes one by one, then save
    #[arg(long)]
    review: bool,
}

#[derive(Debug, Args)]
struct BreaksArgs {
    #[command(flatten)]
    input: InputArgs,
    #[command(flatten)]
    target: TargetArgs,
    /// Put a blank line at these places: their numbers in the list, or all
    #[arg(long, value_name = "N|all", value_delimiter = ',')]
    accept: Vec<String>,
    /// Go through the places one by one, then save
    #[arg(long, conflicts_with = "accept")]
    review: bool,
}

/// Where the new text goes.
#[derive(Debug, Args)]
struct TargetArgs {
    /// Save the new text to this new file
    #[arg(long, value_name = "PATH", conflicts_with = "replace")]
    out: Option<PathBuf>,
    /// Save the new text to the file that was read
    #[arg(long)]
    replace: bool,
    /// Do not ask before replacing the file
    #[arg(long, requires = "replace")]
    yes: bool,
}

/// Where the text comes from.
#[derive(Debug, Args)]
pub(super) struct InputArgs {
    /// Text to check (default: standard input)
    #[arg(conflicts_with = "file")]
    pub(super) text: Option<String>,
    /// Read the text from this file (plain text, Markdown or Org)
    #[arg(long, value_name = "PATH")]
    pub(super) file: Option<PathBuf>,
    #[command(flatten)]
    format: FormatArgs,
}

/// The kind of file.
#[derive(Debug, Args)]
pub(super) struct FormatArgs {
    /// How the text is written (default: from the file name, else Markdown)
    #[arg(long, value_parser = parse_format, value_name = "plain|markdown|org")]
    format: Option<Format>,
}

fn parse_format(s: &str) -> Result<Format, String> {
    s.parse()
}

impl FormatArgs {
    pub(super) fn of(&self, file: Option<&Path>) -> Format {
        self.format
            .or_else(|| file.and_then(Format::of_file))
            .unwrap_or_default()
    }

    /// The format to name in a request: nothing when it changes nothing, so that servers
    /// which do not know formats can still take the text.
    pub(super) fn named(&self, file: Option<&Path>) -> Option<Format> {
        Some(self.of(file)).filter(|f| *f == Format::Org)
    }
}

impl InputArgs {
    pub(super) fn format(&self) -> Format {
        self.format.of(self.file.as_deref())
    }

    pub(super) fn named_format(&self) -> Option<Format> {
        self.format.named(self.file.as_deref())
    }
}

pub fn run(ctx: &Ctx, args: &TextArgs) -> CliResult {
    match &args.cmd {
        TextCmd::Structure(a) => show(ctx, a),
        TextCmd::Repair(a) => repair(ctx, a),
        TextCmd::Breaks(a) => breaks(ctx, a),
    }
}

/// Reads the text; a byte order mark at the start is not part of it.
pub(super) fn read_text(input: &InputArgs) -> CliResult<String> {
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

/// Columns of the paragraph list.
const SIZE_WIDTH: usize = 16;

/// `text structure` (FR-002).
fn show(ctx: &Ctx, args: &StructureArgs) -> CliResult {
    let text = read_text(&args.input)?;
    let found = structure_of(&text, args.input.format())?;
    if ctx.out.json {
        ctx.out.print_json(&found);
        return Ok(exit::OK);
    }
    // Headings stand between the paragraphs, as in the text.
    let mut headings = found.headings.iter().peekable();
    let heading = |h: &HeadingInfo| crate::outln!("{}", ctx.out.bold(&one_line(&h.text)));
    for p in &found.paragraphs {
        while let Some(h) = headings.next_if(|h| h.start < p.start) {
            heading(h);
        }
        let first = findings::visible(&p.first_words);
        // Chinese has no spaces between words.
        let more = p.chars > p.first_words.chars().count() + 2;
        crate::outln!(
            "{:>3} {} {:<SIZE_WIDTH$}   {first}{}",
            p.number,
            if p.assumed { "~" } else { " " },
            size(p),
            if more { " …" } else { "" }
        );
    }
    headings.for_each(heading);
    let lang = Languages::builtin()
        .get(&found.lang)
        .map_or(found.lang.as_str(), |l| l.name);
    crate::outln!(
        "\n{} · {} · {lang}",
        findings::count(found.paragraphs.len(), "paragraph"),
        findings::count(found.headings.len(), "heading"),
    );
    if found.paragraphs.iter().any(|p| p.assumed) {
        crate::outln!("~ no blank lines in this part; the paragraphs are assumed");
    }
    super::write::raw_note(found.looks_raw);
    Ok(exit::OK)
}

fn one_line(s: &str) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    findings::visible(&s)
}

/// `212 characters`, `list, 5 items`, `quotation`.
fn size(p: &ParagraphInfo) -> String {
    match p.kind {
        ParagraphKind::Paragraph => format!("{:>5} characters", thousands(p.chars)),
        ParagraphKind::List => format!("list, {}", findings::count(p.sentences, "item")),
        ParagraphKind::Quotation => "quotation".into(),
    }
}

/// `24,033`.
pub(super) fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

// ------------------------------------------------------------------ new texts

/// Refuses options that cannot work, before anything is read. `instead`: what to use in
/// scripts.
fn check_options(
    ctx: &Ctx,
    input: &InputArgs,
    target: &TargetArgs,
    review: bool,
    instead: &str,
) -> CliResult<()> {
    if review {
        if ctx.out.json {
            return Err(CliError::Usage(format!(
                "`--review` asks questions and has no JSON output; use {instead}"
            )));
        }
        let terminal = std::io::stdin().is_terminal() && std::io::stdout().is_terminal();
        if !terminal && !assume_terminal() {
            return Err(CliError::Usage(format!(
                "`--review` needs a terminal; use {instead} in scripts"
            )));
        }
        if input.text.is_none() && input.file.is_none() {
            return Err(CliError::Usage(
                "`--review` reads answers from standard input; give the text with --file".into(),
            ));
        }
    }
    if target.replace && input.file.is_none() {
        return Err(CliError::Usage(
            "`--replace` needs a file to replace; give the text with --file".into(),
        ));
    }
    if let Some(p) = target.out.as_ref().filter(|p| p.exists()) {
        return Err(CliError::Usage(format!(
            "{} exists; choose a new file, or change the original with --replace",
            p.display()
        )));
    }
    Ok(())
}

/// The text, and the file it is from.
fn read_source(input: &InputArgs) -> CliResult<(Option<Source>, String)> {
    match &input.file {
        Some(p) if input.text.is_none() => {
            let (source, text) = Source::read(p).map_err(|e| match e {
                offlinegloss_core::CoreError::Io { .. } => CliError::Usage(e.to_string()),
                e => e.into(),
            })?;
            Ok((Some(source), text))
        }
        _ => Ok((None, read_text(input)?)),
    }
}

/// Saves the new text where the options say, and asks before the original is replaced
/// (`before`: what to show first). False: the user said no.
fn save_as_named(
    input: &InputArgs,
    target: &TargetArgs,
    source: Option<&Source>,
    text: &str,
    before: impl FnOnce(),
) -> CliResult<bool> {
    let path = match &input.file {
        Some(p) if target.replace => {
            let terminal = std::io::stdin().is_terminal() || assume_terminal();
            if !target.yes && !terminal {
                return Err(CliError::Usage(
                    "`--replace` changes the original file; confirm with --yes".into(),
                ));
            }
            if !target.yes {
                before();
                if !confirm(&format!("Replace {} with the new text?", p.display())) {
                    crate::errln!("Nothing saved.");
                    return Ok(false);
                }
            }
            p
        }
        _ => match &target.out {
            Some(p) => p,
            None => return Ok(true),
        },
    };
    save(source, path, text)?;
    Ok(true)
}

/// Writes the text and says so.
fn save(source: Option<&Source>, path: &Path, text: &str) -> CliResult<()> {
    match source {
        Some(s) => s.save(path, text)?,
        None => {
            use std::io::Write;
            std::fs::File::create_new(path)
                .and_then(|mut f| f.write_all(text.as_bytes()))
                .map_err(|e| offlinegloss_core::CoreError::Io {
                    path: path.to_owned(),
                    source: e,
                })?;
        }
    }
    crate::errln!("Saved to {}.", path.display());
    Ok(())
}

/// The end of a review: asks where to save the text with these `changes`.
fn save_reviewed(
    questions: &mut Questions,
    input: &InputArgs,
    target: &TargetArgs,
    source: Option<&Source>,
    changes: &str,
    text: &str,
) -> CliResult {
    let chosen = if target.replace {
        input.file.clone()
    } else {
        target.out.clone()
    };
    crate::outln!();
    let mut path = match chosen {
        Some(p) => {
            let (yes, stop) = questions.yes(&format!("Save {changes} to {}?", p.display()));
            if !yes {
                crate::outln!("Nothing saved.");
                return Ok(if stop { exit::CANCELLED } else { exit::OK });
            }
            p
        }
        None => match questions.ask(&format!("File to save {changes} to (Enter: none) >")) {
            Reply::Line(l) if !l.is_empty() => PathBuf::from(l),
            Reply::Stop { interrupted: true } => return Ok(exit::CANCELLED),
            _ => {
                crate::outln!("Nothing saved.");
                return Ok(exit::OK);
            }
        },
    };
    let mut agreed = target.replace;
    loop {
        if !agreed && path.exists() {
            let (yes, stop) = questions.yes(&format!("{} exists. Overwrite it?", path.display()));
            if !yes {
                crate::outln!("Nothing saved.");
                return Ok(if stop { exit::CANCELLED } else { exit::OK });
            }
        }
        // A text that was given as an argument has no file whose rules could be followed.
        let result = match source {
            None if path.exists() => {
                std::fs::write(&path, text).map_err(|e| CliError::Data(e.to_string()))
            }
            source => save(source, &path, text),
        };
        let Err(e) = result else {
            return Ok(exit::OK);
        };
        // The decisions are not lost: another file can take the text.
        crate::errln!("error: {}", e.message());
        agreed = false;
        match questions.ask("Another file to save to (Enter: none) >") {
            Reply::Line(l) if !l.is_empty() => path = PathBuf::from(l),
            _ => return Err(CliError::Data("nothing saved".into())),
        }
    }
}

/// The new text on standard output.
fn print_text(text: &str) {
    crate::out!("{text}");
    if std::io::stdout().is_terminal() && !text.ends_with('\n') {
        crate::outln!();
    }
}

// ------------------------------------------------------------------ text repair

const NO_REPAIR: &str = "This text needs no repair.";

/// `text repair` (FR-009 to FR-013). Without `--out`, `--replace` or `--review` no file is
/// written.
fn repair(ctx: &Ctx, args: &RepairArgs) -> CliResult {
    check_options(
        ctx,
        &args.input,
        &args.target,
        args.review,
        "--list and --refuse",
    )?;
    let (source, text) = read_source(&args.input)?;
    let words = KnownWords::open(&ctx.paths)?;
    let has = words.as_ref().map(|w| |word: &str| w.has(word));
    let known = has.as_ref().map(|h| h as Known<'_>);
    let found = Repair::of(&text, args.input.format(), Languages::builtin(), known)?;
    let r = found.result(&args.refuse)?;

    if args.review {
        return review(ctx, args, source.as_ref(), &found, r);
    }
    let target = &args.target;
    // A file without changes is not written again.
    if (!target.replace || !r.changes.is_empty())
        && !save_as_named(&args.input, target, source.as_ref(), &r.text, || {
            summary(&r, false)
        })?
    {
        return Ok(exit::OK);
    }
    if ctx.out.json {
        ctx.out.print_json(&r);
    } else if args.list {
        list(ctx, &r);
    } else if target.out.is_none() && !target.replace {
        print_text(&r.text);
    }
    // Before a question it was shown already.
    if !target.replace || target.yes || r.changes.is_empty() {
        summary(&r, args.list);
    }
    Ok(exit::OK)
}

/// What was done, on standard error: the text itself may go into a file.
fn summary(r: &RepairResult, listed: bool) {
    if r.nothing_to_do {
        crate::errln!("{NO_REPAIR}");
    } else {
        let n = |k: ChangeKind| r.counts.get(&k).copied().unwrap_or(0);
        let some = |k: ChangeKind, one: &str, many: &str| {
            let n = n(k);
            (n > 0).then(|| format!("{} {}", thousands(n), if n == 1 { one } else { many }))
        };
        use ChangeKind::*;
        let out: Vec<String> = [
            some(PageNumber, "page number", "page numbers"),
            some(Noise, "noise line", "noise lines"),
        ]
        .into_iter()
        .flatten()
        .collect();
        let parts: Vec<String> = [
            some(JoinLines, "line joined", "lines joined"),
            some(JoinWord, "split word joined", "split words joined"),
            some(
                KeepHyphen,
                "word joined at its hyphen",
                "words joined at their hyphens",
            ),
            (!out.is_empty()).then(|| format!("{} taken out", out.join(" and "))),
            some(MoveCaption, "caption moved", "captions moved"),
        ]
        .into_iter()
        .flatten()
        .collect();
        if parts.is_empty() {
            crate::errln!("No changes: all of them were refused.");
        } else {
            crate::errln!("{}", parts.join(" · "));
        }
    }
    let doubtful = r.changes.iter().filter(|c| !c.certain).count();
    let mut parts = Vec::new();
    if doubtful > 0 {
        let verb = if doubtful == 1 { "is" } else { "are" };
        parts.push(format!(
            "{} {verb} doubtful",
            findings::count(doubtful, "change")
        ));
    }
    for (kind, what) in [
        (Doubt::Noise, "noise"),
        (Doubt::Columns, "two columns side by side"),
    ] {
        let lines = r.doubtful_lines.iter().filter(|d| d.kind == kind).count();
        if lines > 0 {
            let verb = if lines == 1 { "was" } else { "were" };
            parts.push(format!(
                "{} may be {what} and {verb} kept",
                findings::count(lines, "line")
            ));
        }
    }
    if !parts.is_empty() {
        let hint = if listed { "" } else { ". See them with --list" };
        crate::errln!("{}{hint}", parts.join(", "));
    }
}

/// `изоб- / ражение → изображение`; only the words for lines taken out.
fn words_of(c: &Change) -> String {
    let before = findings::visible(&c.before);
    if c.after.is_empty() || c.after == c.before {
        before
    } else {
        format!("{before} → {}", findings::visible(&c.after))
    }
}

fn list(ctx: &Ctx, r: &RepairResult) {
    let mut rows: Vec<(usize, [String; 6])> = r
        .changes
        .iter()
        .map(|c| {
            let row = [
                c.id.clone(),
                c.line.to_string(),
                c.kind.as_str().to_owned(),
                if c.certain { "" } else { "?" }.to_owned(),
                words_of(c),
                c.reason.clone(),
            ];
            (c.line, row)
        })
        .collect();
    rows.extend(r.doubtful_lines.iter().map(|d| {
        let row = [
            "-".to_owned(),
            d.line.to_string(),
            "kept".to_owned(),
            "?".to_owned(),
            findings::visible(&d.text),
            d.reason.clone(),
        ];
        (d.line, row)
    }));
    if rows.is_empty() {
        return;
    }
    rows.sort_by_key(|r| r.0);
    let rows: Vec<[String; 6]> = rows.into_iter().map(|r| r.1).collect();
    print_table(ctx, ["ID", "LINE", "CHANGE", "", "WORDS", "REASON"], &rows);
}

/// `--review`: asks about every doubtful change, then where to save.
fn review(
    ctx: &Ctx,
    args: &RepairArgs,
    source: Option<&Source>,
    found: &Repair<'_>,
    r: RepairResult,
) -> CliResult {
    summary(&r, true);
    if r.nothing_to_do {
        return Ok(exit::OK);
    }
    let mut questions = Questions::new();
    let mut refuse = args.refuse.clone();
    let doubtful: Vec<&Change> = r.changes.iter().filter(|c| !c.certain).collect();
    'all: for (n, c) in doubtful.iter().enumerate() {
        crate::outln!(
            "\n{} {} · line {} · {} left",
            ctx.out.bold(&c.id),
            c.kind.as_str(),
            c.line,
            doubtful.len() - n - 1
        );
        crate::outln!("  {}\n  {}", words_of(c), c.reason);
        loop {
            let line = match questions.ask("[a]ccept  [s] refuse  [A]ccept all  [q] stop >") {
                Reply::Line(l) => l,
                Reply::Stop { interrupted: true } => {
                    crate::outln!("Nothing saved.");
                    return Ok(exit::CANCELLED);
                }
                Reply::Stop { interrupted: false } => break 'all,
            };
            match line.as_str() {
                "a" => break,
                "s" => {
                    refuse.push(c.id.clone());
                    break;
                }
                "A" => break 'all,
                "q" => {
                    if n + 1 < doubtful.len() || n == 0 {
                        crate::outln!(
                            "The changes that were not asked about are kept as proposed."
                        );
                    }
                    break 'all;
                }
                _ => crate::outln!("Please type a, s, A or q."),
            }
        }
    }
    let r = found.result(&refuse)?;
    if r.changes.is_empty() {
        crate::outln!("\nNo changes.");
        return Ok(exit::OK);
    }
    let changes = findings::count(r.changes.len(), "change");
    save_reviewed(
        &mut questions,
        &args.input,
        &args.target,
        source,
        &changes,
        &r.text,
    )
}

// ------------------------------------------------------------------ text breaks

/// `text breaks` (FR-015 to FR-017). The text is changed only at accepted places.
fn breaks(ctx: &Ctx, args: &BreaksArgs) -> CliResult {
    ctx.settings.write.validate()?;
    let target = &args.target;
    check_options(ctx, &args.input, target, args.review, "--accept")?;
    if args.accept.is_empty() && !args.review && (target.out.is_some() || target.replace) {
        return Err(CliError::Usage(
            "nothing to save: choose places with --accept or --review".into(),
        ));
    }
    let (source, text) = read_source(&args.input)?;
    let found = breaks_of(&text, args.input.format(), &ctx.settings.write)?;
    if args.review {
        return review_breaks(ctx, args, source.as_ref(), &text, &found);
    }
    if args.accept.is_empty() {
        if ctx.out.json {
            ctx.out.print_json(&found);
            return Ok(exit::OK);
        }
        for b in &found.breaks {
            crate::outln!(
                "{}  before “{}”\n    {}",
                ctx.out.bold(&b.id),
                findings::visible(&b.quote),
                findings::visible(&b.reason)
            );
        }
        if found.breaks.is_empty() {
            crate::outln!("{NO_BREAKS}");
        } else {
            crate::errln!(
                "{}. Take them over with --review, or with --accept",
                findings::count(found.breaks.len(), "place")
            );
        }
        return Ok(exit::OK);
    }
    let at = accepted(&args.accept, &found)?;
    let new = accept(&text, &at);
    let summary = || crate::errln!("{}", inserted(at.len()));
    if !at.is_empty() && !save_as_named(&args.input, target, source.as_ref(), &new, summary)? {
        return Ok(exit::OK);
    }
    if ctx.out.json {
        ctx.out.print_json(&serde_json::json!({
            "lang": found.lang,
            "breaks": found.breaks.iter().filter(|b| at.contains(&b.at)).collect::<Vec<_>>(),
            "text": new,
        }));
    } else if target.out.is_none() && !target.replace {
        print_text(&new);
    }
    if at.is_empty() {
        crate::errln!("{NO_BREAKS}");
    } else if !target.replace || target.yes {
        summary();
    }
    Ok(exit::OK)
}

const NO_BREAKS: &str = "No place for a new paragraph: every paragraph is short enough.";

fn inserted(n: usize) -> String {
    format!("{} inserted", findings::count(n, "blank line"))
}

/// The places named by `--accept`, in characters: `2`, `b2` or `all`.
fn accepted(chosen: &[String], found: &BreaksResult) -> CliResult<Vec<usize>> {
    let mut at = Vec::new();
    for c in chosen {
        let c = c.trim();
        if c == "all" {
            return Ok(found.breaks.iter().map(|b| b.at).collect());
        }
        let id = format!("b{}", c.trim_start_matches('b'));
        match found.breaks.iter().find(|b| b.id == id) {
            Some(b) => at.push(b.at),
            None => {
                return Err(CliError::Usage(format!(
                    "there is no place '{c}'; the text has {}",
                    findings::count(found.breaks.len(), "place")
                )));
            }
        }
    }
    at.sort_unstable();
    at.dedup();
    Ok(at)
}

/// `--review`: asks about every place, then where to save.
fn review_breaks(
    ctx: &Ctx,
    args: &BreaksArgs,
    source: Option<&Source>,
    text: &str,
    found: &BreaksResult,
) -> CliResult {
    if found.breaks.is_empty() {
        crate::outln!("{NO_BREAKS}");
        return Ok(exit::OK);
    }
    let mut questions = Questions::new();
    let mut at = Vec::new();
    'all: for (n, b) in found.breaks.iter().enumerate() {
        crate::outln!(
            "\n{} before “{}” · {} left\n  {}",
            ctx.out.bold(&b.id),
            findings::visible(&b.quote),
            found.breaks.len() - n - 1,
            findings::visible(&b.reason)
        );
        loop {
            let line = match questions.ask("[a]ccept  [s]kip  [A]ccept all  [q] stop >") {
                Reply::Line(l) => l,
                Reply::Stop { interrupted: true } => {
                    crate::outln!("Nothing saved.");
                    return Ok(exit::CANCELLED);
                }
                Reply::Stop { interrupted: false } => break 'all,
            };
            match line.as_str() {
                "a" => {
                    at.push(b.at);
                    break;
                }
                "s" => break,
                "A" => {
                    at.extend(found.breaks[n..].iter().map(|b| b.at));
                    break 'all;
                }
                "q" => break 'all,
                _ => crate::outln!("Please type a, s, A or q."),
            }
        }
    }
    if at.is_empty() {
        crate::outln!("\nNo changes.");
        return Ok(exit::OK);
    }
    let changes = findings::count(at.len(), "new paragraph");
    let new = accept(text, &at);
    save_reviewed(
        &mut questions,
        &args.input,
        &args.target,
        source,
        &changes,
        &new,
    )
}
