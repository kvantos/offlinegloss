//! `write review` (specs/008-writing-assistant contracts/cli.md, research R9): one question
//! per finding, on a working copy. Nothing is written before the last question.

use std::io::{BufRead, IsTerminal, Write};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

use clap::Args;
use offlinegloss_core::api::WordingsRequest;
use offlinegloss_core::userdata::write_marks::{self, Identity, Marks};
use offlinegloss_core::write::review::{Review, Sentences, Source, assume_terminal};
use offlinegloss_core::write::text::{Shape, numbered};
use offlinegloss_core::write::{
    self, Category, CheckRequest, Finding, ParagraphBreak, Part, Place, Profile, analyze,
};

use super::{Ctx, FormatArgs, Hide, KindArgs, ask_wordings, model_part, notes, problem_of, rules};
use crate::engine::{self, EngineArgs, Interrupt, RemoteArgs, Selected};
use crate::output::{CliError, CliResult, exit, findings};

#[derive(Debug, Args)]
pub struct ReviewArgs {
    /// The text to go through (plain text, Markdown or Org)
    #[arg(long, value_name = "PATH")]
    file: PathBuf,
    /// Save to this file instead of the one that was read
    #[arg(long, value_name = "PATH")]
    out: Option<PathBuf>,
    #[command(flatten)]
    format: FormatArgs,
    #[command(flatten)]
    kind: KindArgs,
    #[command(flatten)]
    choice: super::ChoiceArgs,
    /// The main message comes late on purpose
    #[arg(long)]
    indirect: bool,
    /// Also go through what the language model finds
    #[arg(long)]
    ai: bool,
    /// Also show dismissed findings; they can be restored
    #[arg(long)]
    show_hidden: bool,
    #[command(flatten)]
    engine: EngineArgs,
    #[command(flatten)]
    remote: RemoteArgs,
}

// ------------------------------------------------------------------ questions

pub(in crate::cmd) enum Reply {
    Line(String),
    /// Ctrl-C, or the end of the input.
    Stop {
        interrupted: bool,
    },
}

/// Reads answers on a thread, so that Ctrl-C is noticed while a question is open. The
/// thread reads only when asked: other questions (memory) use the input too.
pub(in crate::cmd) struct Questions {
    ask: Sender<()>,
    lines: Receiver<Option<String>>,
    /// A read is still open from a question that was interrupted.
    open: bool,
    interrupt: Interrupt,
}

impl Questions {
    pub(in crate::cmd) fn new() -> Self {
        let (ask, asked) = channel::<()>();
        let (tx, lines) = channel();
        std::thread::spawn(move || {
            while asked.recv().is_ok() {
                let mut line = String::new();
                let n = std::io::stdin().lock().read_line(&mut line);
                let line = matches!(n, Ok(n) if n > 0).then_some(line);
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        Self {
            ask,
            lines,
            open: false,
            interrupt: Interrupt::install(true),
        }
    }

    pub(in crate::cmd) fn ask(&mut self, question: &str) -> Reply {
        // Before the question is seen: a Ctrl-C right after it must not be forgotten.
        self.interrupt.set_busy(true);
        crate::out!("{question} ");
        let _ = std::io::stdout().flush();
        if !self.open {
            let _ = self.ask.send(());
            self.open = true;
        }
        loop {
            match self.lines.recv_timeout(Duration::from_millis(50)) {
                Ok(Some(l)) => {
                    self.open = false;
                    return Reply::Line(l.trim().to_owned());
                }
                Err(RecvTimeoutError::Timeout) if !self.interrupt.cancel.is_cancelled() => {}
                end => {
                    self.open = matches!(end, Err(RecvTimeoutError::Timeout));
                    crate::outln!();
                    return Reply::Stop {
                        interrupted: self.open,
                    };
                }
            }
        }
    }

    /// Yes or no; the second value says that it was stopped.
    pub(in crate::cmd) fn yes(&mut self, question: &str) -> (bool, bool) {
        match self.ask(&format!("{question} [y/N]")) {
            Reply::Line(l) => (matches!(l.to_lowercase().as_str(), "y" | "yes"), false),
            Reply::Stop { interrupted } => (false, interrupted),
        }
    }
}

// ------------------------------------------------------------------ the review

struct Session<'a> {
    ctx: &'a Ctx,
    args: &'a ReviewArgs,
    req: CheckRequest,
    shape: Shape,
    review: Review,
    questions: Questions,
    /// Chosen at the first use and kept, so the model stays loaded.
    backend: Option<Selected>,
    /// Else only the paragraphs are checked, and the model has no wordings.
    english: bool,
}

pub fn run(ctx: &Ctx, args: &ReviewArgs) -> CliResult {
    if ctx.out.json {
        return Err(CliError::Usage(
            "`write review` asks questions and has no JSON output; use `write check --json`".into(),
        ));
    }
    let terminal = std::io::stdin().is_terminal() && std::io::stdout().is_terminal();
    if !terminal && !assume_terminal() {
        return Err(CliError::Usage(
            "`write review` needs a terminal; use `write check` in scripts".into(),
        ));
    }
    let (source, text) = Source::read(&args.file).map_err(|e| match e {
        offlinegloss_core::CoreError::Io { .. } => CliError::Usage(e.to_string()),
        e => e.into(),
    })?;
    super::validate(&text, args.format.of(Some(&args.file)), args.ai)?;
    let mut req = CheckRequest {
        intent: args.kind.intent,
        audience: args.kind.audience,
        profile: args.kind.profile,
        indirect: args.indirect,
        model: args.engine.model.clone(),
        format: args.format.named(Some(&args.file)),
        ..CheckRequest::new(text)
    };
    args.choice.apply(&mut req);
    // Unknown sections and paragraphs are refused before anything is shown.
    let chars = analyze::read_chars(&req)?;
    if args.ai {
        analyze::validate_chars(chars)?;
    }
    let marks = Marks::load(&ctx.db()?)?;
    let result = rules(ctx, &req, &marks, args.show_hidden)?;
    notes(&result);
    super::hidden_note(result.summary.hidden, args.show_hidden);
    let format = req.shape(false).format;
    if let Some(line) = findings::assumed(&numbered(&req.text, format).paragraphs()) {
        crate::outln!("{line}");
    }
    let english = result.summary.lang.is_none();
    if !english {
        crate::outln!("{}", write::PARAGRAPHS_ONLY);
    }
    // The kind of text does not change while it is edited.
    req.profile = Some(result.profile);
    req.audience = Some(result.audience);
    let shape = req.shape(result.profile == Profile::Email);
    let mut found = result.findings;

    let questions = Questions::new();
    let mut backend = None;
    if args.ai {
        let chosen = engine::select(ctx, &args.engine, &args.remote)?;
        let hide = Hide {
            marks: &marks,
            shape,
            show: args.show_hidden,
        };
        let model = CheckRequest {
            parts: vec![Part::Model],
            ..req.clone()
        };
        questions.interrupt.set_busy(true);
        match model_part(
            ctx,
            &chosen,
            &questions.interrupt,
            &model,
            &hide,
            found.len(),
        ) {
            Ok((a, _, hidden)) => {
                super::hidden_note(Some(hidden), args.show_hidden);
                found.extend(a.findings);
            }
            // The rule findings can still be reviewed.
            Err(e) if e.code() == "cancelled" => crate::errln!("[cancelled]"),
            Err(e) => crate::errln!("note: no AI check: {}", e.message()),
        }
        backend = Some(chosen);
    }
    let mut s = Session {
        review: Review::new(req.text.clone(), found),
        ctx,
        args,
        req,
        shape,
        questions,
        backend,
        english,
    };
    if s.review.left() == 0 {
        crate::outln!("Nothing found.");
        return Ok(exit::OK);
    }
    let interrupted = s.decide()?;
    s.save(&source, interrupted)
}

impl Session<'_> {
    /// Asks about every finding; `true` when it was stopped with Ctrl-C.
    fn decide(&mut self) -> CliResult<bool> {
        while let Some(f) = self.review.current().cloned() {
            let sentences = Sentences::new(self.review.text(), self.shape);
            let paragraphs = numbered(self.review.text(), self.shape.format).paragraphs();
            let place = f.places.first().cloned();
            let sentence = place.as_ref().map(|p| sentences.around(p));
            let id = sentences.identity(&f, place.as_ref());
            // A number replaces this place with these words.
            let mut choices: Vec<(Place, String)> = match &place {
                Some(p) => f
                    .suggestions
                    .iter()
                    .map(|s| (p.clone(), s.clone()))
                    .collect(),
                None => Vec::new(),
            };
            let texts: Vec<String> = match f.breaks.is_empty() {
                true => choices.iter().map(|c| c.1.clone()).collect(),
                false => f.breaks.iter().map(ParagraphBreak::advice).collect(),
            };
            crate::out!(
                "{}",
                findings::card(
                    &self.ctx.out,
                    &f,
                    sentence.as_ref(),
                    &texts,
                    self.review.left() - 1,
                    &paragraphs
                )
            );
            loop {
                let answer = match self.questions.ask(&menu(&f, texts.len(), self.english)) {
                    Reply::Line(l) => l.to_lowercase(),
                    Reply::Stop { interrupted } => return Ok(interrupted),
                };
                match (answer.as_str(), &place) {
                    ("" | "s", _) => {
                        self.review.skip();
                        break;
                    }
                    ("q", _) => return Ok(false),
                    ("r", _) if f.hidden => {
                        write_marks::restore(&self.ctx.db()?, &id)?;
                        self.review.skip();
                        crate::outln!("Restored: later checks show it again.");
                        break;
                    }
                    ("d", _) if !f.hidden => match self.dismiss(&f, &id)? {
                        Some(true) => break,
                        Some(false) => {}
                        None => return Ok(true),
                    },
                    ("e", Some(p)) => {
                        let q =
                            "New text for the marked words (Enter: no change, -: remove them) >";
                        match self.questions.ask(q) {
                            Reply::Stop { interrupted } => return Ok(interrupted),
                            Reply::Line(l) if l.is_empty() => {}
                            Reply::Line(l) => {
                                let new = if l == "-" { "" } else { l.as_str() };
                                self.replace(p, new)?;
                                break;
                            }
                        }
                    }
                    ("w", Some(p)) if self.english => {
                        for c in self.wordings(&f, p) {
                            let n = f.breaks.len() + choices.len() + 1;
                            crate::outln!("  {n}) {}", findings::visible(&c.1));
                            choices.push(c);
                        }
                    }
                    (n, _) => {
                        let chosen = n.parse::<usize>().ok().and_then(|n| n.checked_sub(1));
                        if let Some(b) = chosen.and_then(|i| f.breaks.get(i)) {
                            self.review.break_at(b);
                            self.check_again()?;
                            break;
                        }
                        let chosen = chosen.and_then(|i| i.checked_sub(f.breaks.len()));
                        if let Some((p, new)) = chosen.and_then(|i| choices.get(i)).cloned() {
                            self.replace(&p, &new)?;
                            break;
                        }
                        crate::outln!("Please type one of the letters or numbers.");
                    }
                }
            }
        }
        Ok(false)
    }

    /// `Some(false)`: the question was left without a decision; `None`: Ctrl-C.
    fn dismiss(&mut self, f: &Finding, id: &Identity) -> CliResult<Option<bool>> {
        let db = self.ctx.db()?;
        if let ("unknown_word", Some(p)) = (f.rule.as_str(), f.places.first()) {
            match self
                .questions
                .ask("Never report it in this [t]ext or in [a]ll texts? (Enter: back) >")
            {
                Reply::Stop { interrupted: true } => return Ok(None),
                Reply::Stop { interrupted: false } => return Ok(Some(false)),
                Reply::Line(l) => match l.to_lowercase().as_str() {
                    "t" => {}
                    "a" => {
                        write_marks::add_words(&db, std::slice::from_ref(&p.quote))?;
                        self.review.skip();
                        self.check_again()?;
                        return Ok(Some(true));
                    }
                    _ => return Ok(Some(false)),
                },
            }
        }
        write_marks::dismiss(&db, id)?;
        self.review.dismiss();
        Ok(Some(true))
    }

    fn replace(&mut self, p: &Place, new: &str) -> CliResult<()> {
        self.review.replace(p.start, p.end, new);
        self.check_again()
    }

    /// Runs the rules on the changed text.
    fn check_again(&mut self) -> CliResult<()> {
        self.req.text = self.review.text().to_owned();
        // An edit can also remove a paragraph; a choice of what is left stays possible.
        let chosen = !self.req.paragraphs.is_empty();
        let n = numbered(&self.req.text, self.shape.format)
            .paragraphs()
            .len();
        self.req.paragraphs.retain(|c| c.first <= n);
        for c in &mut self.req.paragraphs {
            c.last = c.last.min(n);
        }
        if chosen && self.req.paragraphs.is_empty() {
            self.review.refresh(Vec::new());
            return Ok(());
        }
        // An edit can remove the last word; then there is nothing to check.
        let found = match write::language_of(&self.req.text, self.shape.format) {
            Ok(_) => {
                let marks = Marks::load(&self.ctx.db()?)?;
                rules(self.ctx, &self.req, &marks, self.args.show_hidden)?.findings
            }
            Err(_) => Vec::new(),
        };
        self.review.refresh(found);
        Ok(())
    }

    /// Asks the model; whatever goes wrong, the review goes on.
    fn wordings(&mut self, f: &Finding, place: &Place) -> Vec<(Place, String)> {
        let req = WordingsRequest {
            text: self.review.text().to_owned(),
            start: place.start,
            end: place.end,
            problem: Some(problem_of(f, place)),
            needs_fact: f.category == Category::Vague,
            audience: super::audience(self.ctx, &self.args.kind),
            format: self.req.format,
            model: self.args.engine.model.clone(),
            stream: false,
        };
        let result = analyze::validate_length(&req.text)
            .map_err(CliError::from)
            .and_then(|()| {
                if self.backend.is_none() {
                    let b = engine::select(self.ctx, &self.args.engine, &self.args.remote)?;
                    self.backend = Some(b);
                }
                let backend = self.backend.as_ref().expect("set above");
                self.questions.interrupt.set_busy(true);
                ask_wordings(self.ctx, backend, &self.questions.interrupt, &req)
            });
        match result {
            Ok(r) if r.suggestions.is_empty() => crate::outln!("No better wording found."),
            Ok(r) => {
                crate::outln!("For the whole sentence:");
                return r
                    .suggestions
                    .into_iter()
                    .map(|s| (r.place.clone(), s))
                    .collect();
            }
            Err(e) if e.code() == "cancelled" => crate::errln!("[cancelled]"),
            Err(e) => crate::errln!("note: no wordings: {}", e.message()),
        }
        Vec::new()
    }

    fn save(&mut self, source: &Source, interrupted: bool) -> CliResult {
        let stopped = |yes: bool| if yes { exit::CANCELLED } else { exit::OK };
        let changes = self.review.changes();
        if changes.is_empty() {
            crate::outln!("\nNo changes.");
            return Ok(stopped(interrupted));
        }
        let line = |s: &str| {
            let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
            findings::visible(&s)
        };
        crate::outln!("\nChanges:");
        for c in changes {
            if let Some(p) = &c.paragraph {
                crate::outln!("  new paragraph at “{}”", line(p));
                continue;
            }
            let after = match line(&c.after) {
                s if s.is_empty() => "(removed)".into(),
                s => s,
            };
            crate::outln!("  {} → {after}", line(&c.before));
        }
        if changes
            .iter()
            .any(|c| c.after.contains('[') && !c.before.contains('['))
        {
            crate::outln!("Placeholders such as [day, time] still need your words.");
        }
        let n = findings::count(changes.len(), "change");
        let mut target = self.args.out.clone().unwrap_or(self.args.file.clone());
        let (yes, stop) = self
            .questions
            .yes(&format!("Save {n} to {}?", target.display()));
        if !yes {
            crate::outln!("Nothing saved.");
            return Ok(stopped(interrupted || stop));
        }
        loop {
            if !source.is(&target) && target.exists() {
                let (yes, stop) = self
                    .questions
                    .yes(&format!("{} exists. Overwrite it?", target.display()));
                if !yes {
                    crate::outln!("Nothing saved.");
                    return Ok(stopped(stop));
                }
            }
            let Err(e) = source.save(&target, self.review.text()) else {
                break;
            };
            // The decisions are not lost: another file can take them.
            crate::errln!("error: {e}");
            match self
                .questions
                .ask("Another file to save to (Enter: none) >")
            {
                Reply::Line(l) if !l.is_empty() => target = PathBuf::from(l),
                _ => return Err(CliError::Data("nothing saved".into())),
            }
        }
        self.remember()?;
        crate::outln!("Saved {n} to {}.", target.display());
        Ok(exit::OK)
    }

    /// Dismissed findings whose sentences changed after the dismissal stay dismissed in the
    /// saved text.
    fn remember(&self) -> CliResult<()> {
        let db = self.ctx.db()?;
        let marks = Marks::load(&db)?;
        let sentences = Sentences::new(self.review.text(), self.shape);
        for f in self.review.dismissed() {
            let id = sentences.identity(f, f.places.first());
            if !marks.contains(&id) {
                write_marks::dismiss(&db, &id)?;
            }
        }
        Ok(())
    }
}

fn menu(f: &Finding, choices: usize, english: bool) -> String {
    let mut s = match choices {
        0 => String::new(),
        1 if !f.breaks.is_empty() => "[1] new paragraph  ".into(),
        n if !f.breaks.is_empty() => format!("[1-{n}] new paragraph  "),
        1 => "[1] use suggestion  ".into(),
        n => format!("[1-{n}] use suggestion  "),
    };
    if !f.places.is_empty() {
        s.push_str("[e]dit  ");
        if english {
            s.push_str("[w]ordings  ");
        }
    }
    s.push_str(if f.hidden { "[r]estore" } else { "[d]ismiss" });
    s + "  [s]kip  [q]uit >"
}
