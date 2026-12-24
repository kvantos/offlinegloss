//! `phrase`: other ways to say a word or an idea (specs/009-phrase-finder contracts/cli.md).
//! Nothing here writes to the history (FR-016).

use std::io::IsTerminal;

use clap::Args;
use offlinegloss_core::phrase::{
    self, Group, Kind, NO_THESAURUS, Part, PhraseItem, PhraseQuery, PhraseResult, Register,
    THESAURUS_OFF, bank,
};

use super::Ctx;
use crate::engine::{EngineArgs, RemoteArgs};
use crate::output::{CliError, CliResult, exit};

#[derive(Debug, Args)]
pub struct PhraseArgs {
    /// A word, an expression, a phrase bank function, or an idea in a few words
    #[arg(required_unless_present = "functions")]
    pub query: Option<String>,
    /// The sentence QUERY stands in: replacements that fit it
    #[arg(long = "in", value_name = "SENTENCE")]
    pub sentence: Option<String>,
    /// Only these kinds (repeatable): synonym, bank, phrasing, idiom, phrasal-verb, saying
    #[arg(long = "kind", value_parser = parse_kind, value_name = "KIND")]
    pub kinds: Vec<Kind>,
    /// Only results of this register
    #[arg(long, value_parser = parse_register, value_name = "formal|neutral|informal")]
    pub register: Option<Register>,
    /// Also ask the language model: phrasings, idioms, phrasal verbs and sayings
    #[arg(long)]
    pub ai: bool,
    /// Every sense, and dated and offensive synonyms
    #[arg(long)]
    pub all: bool,
    /// List the phrase bank functions
    #[arg(long, conflicts_with_all = ["query", "sentence", "kinds", "register", "ai", "all"])]
    pub functions: bool,
    #[command(flatten)]
    pub engine: EngineArgs,
    #[command(flatten)]
    pub remote: RemoteArgs,
}

fn parse_kind(s: &str) -> Result<Kind, String> {
    let k = s.replace('-', "_");
    Kind::ALL
        .into_iter()
        .find(|x| x.as_str() == k)
        .ok_or_else(|| "expected synonym, bank, phrasing, idiom, phrasal-verb or saying".to_owned())
}

fn parse_register(s: &str) -> Result<Register, String> {
    Register::parse(s).ok_or_else(|| "expected formal, neutral or informal".to_owned())
}

impl PhraseArgs {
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

    /// `--ai`, also implied by asking only for model kinds.
    fn wants_model(&self) -> bool {
        self.ai || (!self.kinds.is_empty() && self.kinds.iter().all(|k| k.is_model()))
    }

    fn query(&self) -> PhraseQuery {
        let mut q = PhraseQuery::new(self.query.clone().unwrap_or_default());
        q.sentence = self.sentence.clone();
        q.kinds = self.kinds.clone();
        q.register = self.register;
        q.all = self.all;
        q.model = self.engine.model.clone();
        q
    }
}

pub fn run(ctx: &Ctx, args: &PhraseArgs) -> CliResult {
    if args.functions {
        return functions(ctx);
    }
    let ai = args.wants_model();
    if !ai && let Some(opt) = args.model_option() {
        return Err(CliError::Usage(format!("{opt} needs --ai")));
    }
    let q = args.query();
    q.validate()?;
    if ai {
        let mut mq = q.clone();
        mq.parts = vec![Part::Model];
        phrase::validate_model_query(&mq)?;
    }

    let db = ctx.db()?;
    let result = phrase::search_installed(&q, &db, &ctx.paths)?;
    drop(db);

    if ai {
        let mut mq = q.clone();
        mq.parts = vec![Part::Model];
        return super::phrase_ai::run(ctx, args, &mq, result, false);
    }

    if ctx.out.json {
        ctx.out.print_json(&result);
        return Ok(exit::OK);
    }
    notes(&result);
    print(ctx, &result);
    if result.count() == 0 {
        if std::io::stdin().is_terminal() && std::io::stderr().is_terminal() {
            if super::confirm("Nothing found offline. Ask the model?") {
                let mut mq = q.clone();
                mq.parts = vec![Part::Model];
                return super::phrase_ai::run(ctx, args, &mq, result, true);
            }
        } else {
            crate::errln!("Nothing found offline. Phrasings and idioms need the model: add --ai.");
        }
    } else if q.wants_model_kinds() && q.sentence.is_none() {
        crate::errln!("Phrases and idioms need the model: add --ai.");
    } else if q.sentence.is_some() {
        crate::errln!("Fit to the sentence was not checked: add --ai.");
    }
    Ok(exit::OK)
}

/// Notes on stderr: base form, left-out results, checks that did not run.
pub(super) fn notes(r: &PhraseResult) {
    if let Some(b) = &r.base_form {
        crate::errln!("Showing results for \"{b}\".");
    }
    for s in &r.skipped {
        if s.reason == NO_THESAURUS {
            crate::errln!("No thesaurus installed: offlinegloss dict install oewn-en");
        } else if let Some(ids) = s.reason.strip_prefix(THESAURUS_OFF) {
            let first = ids.split(", ").next().unwrap_or(ids);
            crate::errln!("The thesaurus is switched off: offlinegloss dict enable {first}");
        } else {
            crate::errln!("note: {} not searched: {}", s.check, s.reason);
        }
    }
    if r.hidden > 0 {
        crate::errln!(
            "note: {} more left out (--all shows them: further senses, dated and offensive words)",
            r.hidden
        );
    }
}

fn heading(g: &Group) -> &'static str {
    if g.results.iter().any(|i| i.sentence.is_some()) {
        return "REPLACEMENTS (AI)";
    }
    match g.kind {
        Kind::Synonym => "SYNONYMS",
        Kind::Bank => "PHRASE BANK",
        Kind::Phrasing => "PHRASINGS (AI)",
        Kind::Idiom => "IDIOMS (AI)",
        Kind::PhrasalVerb => "PHRASAL VERBS (AI)",
        Kind::Saying => "SAYINGS (AI)",
    }
}

/// A synonym with its marks: `dimwit (informal)`, `succour (dated)`.
fn marked(i: &PhraseItem) -> String {
    let mut marks: Vec<&str> = Vec::new();
    if matches!(i.register, Register::Informal | Register::Formal) {
        marks.push(i.register.as_str());
    }
    marks.extend(i.labels.iter().map(String::as_str));
    if marks.is_empty() {
        i.text.clone()
    } else {
        format!("{} ({})", i.text, marks.join(", "))
    }
}

/// The groups on stdout, under one heading per kind; each bank function has its own.
pub(super) fn print(ctx: &Ctx, r: &PhraseResult) {
    let mut last: Option<Kind> = None;
    for g in &r.groups {
        let new_heading = last != Some(g.kind) || g.kind == Kind::Bank;
        if new_heading {
            if last.is_some() {
                crate::outln!();
            }
            let mut h = heading(g).to_owned();
            if let Some(f) = &g.function {
                h = format!(
                    "{h} · {} — {}",
                    f.id,
                    g.meaning.as_deref().unwrap_or(&f.name)
                );
            }
            crate::outln!("{}", ctx.out.bold(&h));
            last = Some(g.kind);
        }
        match g.kind {
            Kind::Synonym => print_synonyms(ctx, g),
            Kind::Bank => print_bank(ctx, g),
            _ => print_model(ctx, g),
        }
    }
}

fn print_synonyms(ctx: &Ctx, g: &Group) {
    let pos = g.pos.as_deref().unwrap_or("");
    crate::outln!(
        " {}  {}",
        ctx.out.dim(&format!("{pos:<4}")),
        g.meaning.as_deref().unwrap_or("")
    );
    let words: Vec<String> = g.results.iter().map(marked).collect();
    crate::outln!("       {}", words.join(" · "));
}

/// Like the model's groups: phrase, register and meaning, then the example (T029, C2).
fn print_bank(ctx: &Ctx, g: &Group) {
    let width = g
        .results
        .iter()
        .map(|i| super::display_width(&i.text))
        .max()
        .unwrap_or(0);
    for i in &g.results {
        let level = i.level.map_or("  ".to_owned(), |l| format!("{l} "));
        let pad = " ".repeat(width - super::display_width(&i.text));
        crate::outln!(
            " {level}{}{pad}  {:<8}  {}",
            i.text,
            i.register.as_str(),
            i.meaning.as_deref().unwrap_or("")
        );
        if let Some(e) = &i.example {
            crate::outln!("     {}", ctx.out.dim(&format!("\"{e}\"")));
        }
    }
}

fn print_model(ctx: &Ctx, g: &Group) {
    let width = g
        .results
        .iter()
        .map(|i| super::display_width(&i.text))
        .max()
        .unwrap_or(0);
    for i in &g.results {
        let pad = " ".repeat(width - super::display_width(&i.text));
        if let Some(s) = &i.sentence {
            crate::outln!(" {}{pad}  {:<8}  {s}", i.text, i.register.as_str());
            continue;
        }
        crate::outln!(
            " {}{pad}  {:<8}  {}",
            i.text,
            i.register.as_str(),
            i.meaning.as_deref().unwrap_or("")
        );
        let note = if i.confirmed == Some(false) {
            "  (not confirmed)"
        } else {
            ""
        };
        if let Some(e) = &i.example {
            crate::outln!("   {}{note}", ctx.out.dim(&format!("\"{e}\"")));
        } else if !note.is_empty() {
            crate::outln!("  {note}");
        }
        if !i.also.is_empty() {
            crate::outln!(
                "   {}",
                ctx.out
                    .dim(&format!("also in the dictionary: {}", i.also.join("; ")))
            );
        }
    }
}

/// `--functions`: the phrase bank functions.
fn functions(ctx: &Ctx) -> CliResult {
    let list = bank::functions();
    if ctx.out.json {
        ctx.out
            .print_json(&serde_json::json!({ "functions": list }));
        return Ok(exit::OK);
    }
    let rows: Vec<[String; 3]> = list
        .iter()
        .map(|f| [f.id.clone(), f.phrases.to_string(), f.description.clone()])
        .collect();
    super::print_table(ctx, ["FUNCTION", "PHRASES", "DESCRIPTION"], &rows);
    Ok(exit::OK)
}
