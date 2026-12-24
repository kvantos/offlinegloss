//! Phrase finder: other ways to say a word or an idea (specs/009-phrase-finder).
//!
//! Synonyms come from installed thesauri and phrases from the built-in phrase bank; both
//! are instant and need no model ([`search_offline`]). Phrasings, idioms, phrasal verbs and
//! sayings come from the model through [`crate::backend::Backend::phrase_model`], and every
//! answer goes through [`checks`]. Queries are never stored (FR-016).

pub mod bank;
pub mod checks;
pub mod en;
pub mod eval;
pub mod prompt;
pub mod thesaurus;

use serde::{Deserialize, Serialize};

use crate::cancel::CancelFlag;
use crate::dict::ogdict::DictKind;
use crate::dict::registry::{self, OpenDict};
use crate::lang::{ScriptGuess, detect_script};
use crate::llm::{LlmEngine, LlmError, PromptFormat};
use crate::paths::Paths;
use crate::userdata::db::UserDb;
use crate::write::analyze::{Answer, Check, ask_twice};
use crate::write::{ModelRun, Skipped};
use crate::{CoreError, Result};

/// data-model.md §1 PhraseQuery.query: at most this many characters after trimming.
pub const MAX_QUERY_CHARS: usize = 200;
/// data-model.md §1 PhraseQuery.sentence: at most this many characters.
pub const MAX_SENTENCE_CHARS: usize = 500;

/// Kind of a result group (data-model.md §2 Group.kind), in display order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Synonym,
    Bank,
    Phrasing,
    Idiom,
    PhrasalVerb,
    Saying,
}

impl Kind {
    pub const ALL: [Kind; 6] = [
        Kind::Synonym,
        Kind::Bank,
        Kind::Phrasing,
        Kind::Idiom,
        Kind::PhrasalVerb,
        Kind::Saying,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Synonym => "synonym",
            Kind::Bank => "bank",
            Kind::Phrasing => "phrasing",
            Kind::Idiom => "idiom",
            Kind::PhrasalVerb => "phrasal_verb",
            Kind::Saying => "saying",
        }
    }

    /// Kinds that come from the model.
    pub fn is_model(self) -> bool {
        matches!(
            self,
            Kind::Phrasing | Kind::Idiom | Kind::PhrasalVerb | Kind::Saying
        )
    }
}

/// data-model.md §2 Result.register; a query asks only for the first three.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Register {
    Formal,
    Neutral,
    Informal,
    Unknown,
}

impl Register {
    pub fn as_str(self) -> &'static str {
        match self {
            Register::Formal => "formal",
            Register::Neutral => "neutral",
            Register::Informal => "informal",
            Register::Unknown => "unknown",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "formal" => Some(Register::Formal),
            "neutral" => Some(Register::Neutral),
            "informal" => Some(Register::Informal),
            _ => None,
        }
    }
}

/// data-model.md §2 Result.source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Thesaurus,
    PhraseBank,
    Model,
}

/// data-model.md §1 PhraseQuery.parts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    Offline,
    Model,
}

fn offline_only() -> Vec<Part> {
    vec![Part::Offline]
}

/// A search (data-model.md §1 PhraseQuery); also the body of `POST /v1/phrase`. Lives only
/// while the search runs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PhraseQuery {
    pub query: String,
    #[serde(default)]
    pub sentence: Option<String>,
    #[serde(default)]
    pub kinds: Vec<Kind>,
    #[serde(default)]
    pub register: Option<Register>,
    #[serde(default = "offline_only")]
    pub parts: Vec<Part>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub all: bool,
    #[serde(default)]
    pub stream: bool,
}

impl PhraseQuery {
    pub fn new(query: impl Into<String>) -> Self {
        Self {
            query: query.into(),
            sentence: None,
            kinds: Vec::new(),
            register: None,
            parts: offline_only(),
            model: None,
            all: false,
            stream: false,
        }
    }

    /// Whether results of `kind` are asked for (no kinds = all).
    pub fn wants(&self, kind: Kind) -> bool {
        self.kinds.is_empty() || self.kinds.contains(&kind)
    }

    /// Whether any model kind is asked for.
    pub fn wants_model_kinds(&self) -> bool {
        Kind::ALL.iter().any(|k| k.is_model() && self.wants(*k))
    }

    pub fn has_part(&self, part: Part) -> bool {
        self.parts.contains(&part)
    }

    /// The query trimmed.
    pub fn text(&self) -> &str {
        self.query.trim()
    }

    /// Declines queries that cannot be searched: empty, too long, not English, or a word
    /// that is not in its sentence (data-model.md §1).
    pub fn validate(&self) -> Result<()> {
        let q = self.text();
        if q.is_empty() {
            return Err(CoreError::InvalidInput("the query is empty".into()));
        }
        let n = q.chars().count();
        if n > MAX_QUERY_CHARS {
            return Err(CoreError::InvalidInput(format!(
                "the query has {n} characters; at most {MAX_QUERY_CHARS} \
                 (to check a text, use `write check`)"
            )));
        }
        if !is_english(q) {
            return Err(CoreError::InvalidInput("only English is supported".into()));
        }
        if self.register == Some(Register::Unknown) {
            return Err(CoreError::InvalidInput(
                "register must be formal, neutral or informal".into(),
            ));
        }
        if let Some(s) = &self.sentence {
            let n = s.chars().count();
            if s.trim().is_empty() || n > MAX_SENTENCE_CHARS {
                return Err(CoreError::InvalidInput(format!(
                    "the sentence must have 1 to {MAX_SENTENCE_CHARS} characters"
                )));
            }
            if !is_english(s) {
                return Err(CoreError::InvalidInput("only English is supported".into()));
            }
            if find_words(s, q).is_none() {
                return Err(CoreError::InvalidInput(format!(
                    "\"{q}\" is not in the sentence"
                )));
            }
        }
        Ok(())
    }
}

/// No Han or Cyrillic letters (001 research R4).
fn is_english(text: &str) -> bool {
    matches!(
        detect_script(text),
        ScriptGuess::Latin | ScriptGuess::Unknown
    )
}

/// Byte range of the first case-insensitive occurrence of `words` in `sentence` that starts
/// and ends at word boundaries.
pub fn find_words(sentence: &str, words: &str) -> Option<std::ops::Range<usize>> {
    let hay = sentence.to_lowercase();
    let needle = words.trim().to_lowercase();
    if needle.is_empty() || hay.len() != sentence.len() {
        // Lowercasing changed byte lengths (rare letters): fall back to an exact match.
        return find_exact(sentence, words.trim());
    }
    let is_word = |c: char| c.is_alphanumeric() || c == '\'' || c == '’' || c == '-';
    let mut from = 0;
    while let Some(at) = hay[from..].find(&needle) {
        let start = from + at;
        let end = start + needle.len();
        let before = hay[..start].chars().next_back().is_none_or(|c| !is_word(c));
        let after = hay[end..].chars().next().is_none_or(|c| !is_word(c));
        if before && after {
            return Some(start..end);
        }
        from = start + needle.chars().next().map_or(1, char::len_utf8);
    }
    None
}

fn find_exact(sentence: &str, words: &str) -> Option<std::ops::Range<usize>> {
    sentence.find(words).map(|s| s..s + words.len())
}

/// A phrase bank function named in a bank group (contracts/http-api.md).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FunctionRef {
    pub id: String,
    pub name: String,
}

/// One result (data-model.md §2 Result).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PhraseItem {
    pub text: String,
    pub meaning: Option<String>,
    pub register: Register,
    #[serde(default)]
    pub labels: Vec<String>,
    pub example: Option<String>,
    pub source: Source,
    pub confirmed: Option<bool>,
    pub level: Option<u8>,
    pub sentence: Option<String>,
    /// Model expressions that a dictionary lists with more meanings than the one given.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub also: Vec<String>,
}

impl PhraseItem {
    /// A result with only text, register and source set.
    pub fn new(text: impl Into<String>, register: Register, source: Source) -> Self {
        Self {
            text: text.into(),
            meaning: None,
            register,
            labels: Vec::new(),
            example: None,
            source,
            confirmed: None,
            level: None,
            sentence: None,
            also: Vec::new(),
        }
    }
}

/// A group of results (data-model.md §2 Group).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Group {
    pub kind: Kind,
    pub pos: Option<String>,
    pub meaning: Option<String>,
    /// Synonyms: the sense's first example, when the thesaurus has one.
    #[serde(default)]
    pub example: Option<String>,
    pub function: Option<FunctionRef>,
    pub results: Vec<PhraseItem>,
}

/// The result of a search (data-model.md §2 PhraseResult).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PhraseResult {
    pub query: String,
    pub base_form: Option<String>,
    pub groups: Vec<Group>,
    pub hidden: usize,
    #[serde(default)]
    pub skipped: Vec<Skipped>,
    pub model: Option<ModelRun>,
}

impl PhraseResult {
    pub fn empty(query: &str) -> Self {
        Self {
            query: query.to_owned(),
            base_form: None,
            groups: Vec::new(),
            hidden: 0,
            skipped: Vec::new(),
            model: None,
        }
    }

    /// Number of results in all groups.
    pub fn count(&self) -> usize {
        self.groups.iter().map(|g| g.results.len()).sum()
    }

    /// Puts groups in the order of data-model.md §2 PhraseResult.groups (stable).
    pub fn sort_groups(&mut self) {
        self.groups.sort_by_key(|g| g.kind);
    }
}

/// `skipped` entry when no thesaurus is installed.
pub const NO_THESAURUS: &str = "no thesaurus installed";

/// Start of the `skipped` reason when every installed thesaurus is switched off; their ids
/// follow, separated by commas.
pub const THESAURUS_OFF: &str = "thesaurus switched off: ";

/// [`search_offline`] with the enabled thesauri of this device. When there is none, but an
/// installed one is switched off, the reason says so.
pub fn search_installed(q: &PhraseQuery, db: &UserDb, paths: &Paths) -> Result<PhraseResult> {
    let thesauri = registry::open_enabled_kind(db, paths, &[], DictKind::Thesaurus)?;
    let mut out = search_offline(q, &thesauri)?;
    if thesauri.is_empty() {
        let off: Vec<String> = registry::list(db, paths)?
            .dictionaries
            .into_iter()
            .filter(|d| d.meta.kind == DictKind::Thesaurus)
            .map(|d| d.id)
            .collect();
        if !off.is_empty() {
            for s in out.skipped.iter_mut().filter(|s| s.reason == NO_THESAURUS) {
                s.reason = format!("{THESAURUS_OFF}{}", off.join(", "));
            }
        }
    }
    Ok(out)
}

/// The offline part of a search: synonyms from `thesauri` and phrase bank functions. Never
/// loads a model, never writes anything (FR-007, FR-016).
pub fn search_offline(q: &PhraseQuery, thesauri: &[OpenDict]) -> Result<PhraseResult> {
    q.validate()?;
    let mut out = PhraseResult::empty(&q.query);
    if q.wants(Kind::Synonym) {
        if thesauri.is_empty() {
            out.skipped.push(Skipped {
                check: "synonyms".into(),
                reason: NO_THESAURUS.into(),
            });
        } else {
            let pos = q
                .sentence
                .as_deref()
                .and_then(|s| thesaurus::word_class_in(s, q.text()));
            let t = thesaurus::search(thesauri, q.text(), q.all, pos)?;
            out.base_form = t.base_form;
            out.hidden += t.hidden;
            out.groups.extend(t.groups);
        }
    }
    if q.wants(Kind::Bank) && q.sentence.is_none() {
        out.groups.extend(bank::search(q.text()));
    }
    if let Some(r) = q.register {
        for g in &mut out.groups {
            g.results
                .retain(|i| i.register == r || i.register == Register::Unknown);
        }
        out.groups.retain(|g| !g.results.is_empty());
    }
    out.sort_groups();
    Ok(out)
}

/// What the model part adds (data-model.md §2): checked groups of model kinds, checks that
/// did not run, and which model ran.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PhraseModelResult {
    pub groups: Vec<Group>,
    #[serde(default)]
    pub skipped: Vec<Skipped>,
    pub model: ModelRun,
}

/// The checked answer of one model request, for the backends and the evaluation.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelPart {
    pub groups: Vec<Group>,
    pub skipped: Vec<Skipped>,
    /// What the checks dropped and relabelled, for the evaluation report.
    pub checked: CheckCounts,
    pub answers: Vec<Answer>,
}

/// Results dropped by check and phrasal verbs relabelled (checks::Checked).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CheckCounts {
    pub dropped_by: std::collections::BTreeMap<&'static str, usize>,
    pub relabelled: usize,
}

/// Declines a model request that cannot run, before a model is loaded.
pub fn validate_model_query(q: &PhraseQuery) -> Result<()> {
    q.validate()?;
    if prompt::model_kinds(q).is_empty() {
        return Err(CoreError::InvalidInput(
            "the model finds phrasings, idioms, phrasal verbs and sayings; none was asked for"
                .into(),
        ));
    }
    if q.sentence.is_some() && !q.wants(Kind::Phrasing) {
        return Err(CoreError::InvalidInput(
            "with a sentence the model gives replacements, of kind phrasing; ask for that kind"
                .into(),
        ));
    }
    Ok(())
}

/// Asks `engine` for other ways to say `q` and checks the answer against `dicts`, the
/// English dictionaries (R4, R5). An answer that cannot be read twice is an error the caller
/// shows after the offline results.
pub fn ask_model(
    engine: &dyn LlmEngine,
    q: &PhraseQuery,
    dicts: &[OpenDict],
    cancel: &CancelFlag,
) -> std::result::Result<ModelPart, LlmError> {
    validate_model_query(q)?;
    if engine.model_info().prompt_format == PromptFormat::LangTag {
        return Err(LlmError::ModelNeeded(
            "the phrase finder needs a general model; a translation-only model cannot do it".into(),
        ));
    }
    let unreadable = |answers: &[Answer]| LlmError::InvalidOutput {
        raw: answers.last().map(|a| a.raw.clone()).unwrap_or_default(),
    };
    let (c, answers) = if let Some(sentence) = q.sentence.as_deref() {
        let req = prompt::replace(sentence, q.text(), q.register);
        let (raw, answers) = ask_twice(
            engine,
            cancel,
            Check::Wordings,
            req,
            checks::parse_replacements,
        )?;
        let Some(raw) = raw else {
            return Err(unreadable(&answers));
        };
        (checks::check_replacements(q, raw), answers)
    } else {
        let req = prompt::ideas(q.text(), &prompt::model_kinds(q), q.register);
        let (raw, answers) = ask_twice(engine, cancel, Check::Wordings, req, checks::parse_ideas)?;
        let Some(raw) = raw else {
            return Err(unreadable(&answers));
        };
        (checks::check_ideas(q, raw, dicts)?, answers)
    };
    Ok(ModelPart {
        groups: c.groups,
        skipped: c.skipped,
        checked: CheckCounts {
            dropped_by: c.dropped_by,
            relabelled: c.relabelled,
        },
        answers,
    })
}
