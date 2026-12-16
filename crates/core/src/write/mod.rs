//! Writing assistant (specs/008-writing-assistant): explains what could be better in an
//! English text. Fixed rules give instant findings without a model; nothing here changes
//! or stores the text.

pub mod analyze;
pub mod en;
pub mod eval;
pub mod intent;
pub mod profile;
pub mod prompt;
pub mod review;
pub mod rules;
pub mod text;
pub mod wording;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::lang::{Lang, LetterCounts};
use crate::{CoreError, Result};

pub use analyze::Analysis;
pub use intent::{Audience, Intent};
pub use profile::{Limits, Profile, WriteSettings};
pub use rules::spelling::Speller;

use text::{CharMap, Document};

/// Longest text the rules accept, in characters (data-model.md §1).
pub const MAX_CHARS: usize = 100_000;

/// What to check; lives only while the check runs (data-model.md §1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckRequest {
    pub text: String,
    #[serde(default)]
    pub intent: Option<Intent>,
    #[serde(default)]
    pub audience: Option<Audience>,
    #[serde(default)]
    pub profile: Option<Profile>,
    /// A late main message is intended.
    #[serde(default)]
    pub indirect: bool,
    #[serde(default = "rules_only")]
    pub parts: Vec<Part>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub stream: bool,
}

fn rules_only() -> Vec<Part> {
    vec![Part::Rules]
}

impl CheckRequest {
    /// A rules-only check of `text`.
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            intent: None,
            audience: None,
            profile: None,
            indirect: false,
            parts: rules_only(),
            model: None,
            stream: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    Rules,
    Model,
}

/// Declares [`Category`] with its wire names; the order is the one of data-model.md §2 and
/// decides between overlapping word findings of the same length.
macro_rules! categories {
    ($($variant:ident => $name:literal),+ $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum Category { $($variant),+ }

        impl Category {
            pub const ALL: &'static [Category] = &[$(Category::$variant),+];

            pub fn as_str(self) -> &'static str {
                match self { $(Category::$variant => $name),+ }
            }
        }
    };
}

categories! {
    LongSentence => "long_sentence",
    HardToRead => "hard_to_read",
    SimplerWord => "simpler_word",
    Filler => "filler",
    Passive => "passive",
    Harsh => "harsh",
    Vague => "vague",
    Spelling => "spelling",
    Mechanics => "mechanics",
    Consistency => "consistency",
    Parallelism => "parallelism",
    Redundant => "redundant",
    Structure => "structure",
    MissingPart => "missing_part",
    MainMessage => "main_message",
    Tone => "tone",
    Grammar => "grammar",
    Report => "report",
}

impl Category {
    /// The name for people: `simpler word`.
    pub fn label(self) -> String {
        self.as_str().replace('_', " ")
    }
}

impl std::str::FromStr for Category {
    type Err = String;
    fn from_str(s: &str) -> std::result::Result<Self, String> {
        // "simpler word" as it is shown, and "simpler-word", mean the same.
        let name = s.trim().to_lowercase().replace([' ', '-'], "_");
        Category::ALL
            .iter()
            .copied()
            .find(|c| c.as_str() == name)
            .ok_or_else(|| {
                let known: Vec<_> = Category::ALL.iter().map(|c| c.as_str()).collect();
                format!("unknown category '{s}' (known: {})", known.join(", "))
            })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    Rule,
    Model,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Priority {
    High,
    Normal,
    Low,
}

/// Where a finding is: characters (code points) from 0, `end` exclusive, and the words there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub start: usize,
    pub end: usize,
    pub quote: String,
}

/// One piece of advice (data-model.md §2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Finding {
    /// `r1…` for rules, `m1…` for the model.
    pub id: String,
    pub category: Category,
    /// Stable name of the check.
    pub rule: String,
    pub origin: Origin,
    pub priority: Priority,
    /// Empty: the whole text.
    pub places: Vec<Place>,
    pub reason: String,
    /// At most three replacements for the place, or phrases to add.
    pub suggestions: Vec<String>,
    /// A dismissed finding that is shown on request (CLI only).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
}

/// A check that did not run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Skipped {
    pub check: String,
    pub reason: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    pub sentences: usize,
    pub words: usize,
    /// Flesch–Kincaid grade over the text, one decimal.
    pub grade: f32,
    pub reading_secs: u32,
    pub by_category: BTreeMap<Category, usize>,
    pub off: Vec<Category>,
    pub skipped: Vec<Skipped>,
    /// Dismissed findings left out (CLI only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hidden: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MainMessage {
    pub quote: String,
    pub start: usize,
    pub end: usize,
    pub early: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tone {
    pub fits: bool,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelError {
    pub code: String,
    pub message: String,
}

/// The model part: which model ran and how it ended.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelRun {
    pub id: String,
    pub reason: String,
    pub notes: Vec<String>,
    pub ms: u64,
    pub error: Option<ModelError>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckResult {
    pub profile: Profile,
    pub intent: Option<Intent>,
    pub intent_proposed: bool,
    pub audience: Audience,
    pub summary: Summary,
    pub findings: Vec<Finding>,
    pub main_message: Option<MainMessage>,
    pub tone: Option<Tone>,
    pub model: Option<ModelRun>,
}

fn by_category(findings: &[Finding]) -> BTreeMap<Category, usize> {
    let mut n = BTreeMap::new();
    for f in findings {
        *n.entry(f.category).or_default() += 1;
    }
    n
}

impl CheckResult {
    /// Adds the model part after the rule findings.
    pub fn add_analysis(&mut self, a: Analysis, model: ModelRun) {
        self.intent = Some(a.intent);
        self.intent_proposed = a.intent_proposed;
        self.audience = a.audience;
        self.main_message = a.main_message;
        self.tone = a.tone;
        self.findings.extend(a.findings);
        self.summary.by_category = by_category(&self.findings);
        self.summary.skipped.extend(a.skipped);
        self.model = Some(model);
    }
}

/// Declines texts that cannot be checked: empty, too long, or not English (FR-006).
pub fn validate_text(text: &str) -> Result<()> {
    if text.trim().is_empty() {
        return Err(CoreError::InvalidInput("the text is empty".into()));
    }
    let chars = text.chars().count();
    if chars > MAX_CHARS {
        return Err(CoreError::InvalidInput(format!(
            "the text has {chars} characters; at most {MAX_CHARS} can be checked"
        )));
    }
    let letters = LetterCounts::of(text);
    if letters.of_lang(Lang::En) * 2 <= letters.total() || en::rules().is_other_language(text) {
        return Err(CoreError::InvalidInput(
            "only English texts can be checked".into(),
        ));
    }
    Ok(())
}

/// Runs the rules over `req.text`. Needs no model and no network; the same text, settings
/// and dictionaries give the same result (FR-007).
pub fn check_rules(
    req: &CheckRequest,
    settings: &WriteSettings,
    speller: &Speller,
) -> Result<CheckResult> {
    validate_text(&req.text)?;
    let text = req.text.as_str();
    let profile = settings.profile_for(req.profile, req.intent, text);
    let doc = Document::parse(text, profile == Profile::Email);
    let off = settings.off.clone();

    let cx = rules::Context {
        doc: &doc,
        profile,
        limits: settings.limits(profile),
        lang: en::rules(),
    };
    let (mut raw, skipped) = rules::run(&cx, speller)?;
    raw.retain(|f| !off.contains(&f.category));
    rules::resolve_overlaps(&mut raw);
    rules::sort(&mut raw);

    let map = CharMap::new(text);
    let findings: Vec<Finding> = raw
        .into_iter()
        .enumerate()
        .map(|(i, f)| f.finding(format!("r{}", i + 1), Origin::Rule, text, &map))
        .collect();

    let stats = doc.stats();
    Ok(CheckResult {
        profile,
        intent: req.intent,
        intent_proposed: false,
        audience: req.audience.unwrap_or(settings.audience),
        summary: Summary {
            sentences: stats.sentences,
            words: stats.words,
            grade: stats.grade,
            reading_secs: stats.reading_secs,
            by_category: by_category(&findings),
            off,
            skipped,
            hidden: None,
        },
        findings,
        main_message: None,
        tone: None,
        model: None,
    })
}
