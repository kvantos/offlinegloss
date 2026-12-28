//! Writing assistant (specs/008-writing-assistant): explains what could be better in an
//! English text. Fixed rules give instant findings without a model; nothing here changes
//! or stores the text.

pub mod analyze;
pub mod en;
pub mod eval;
pub mod intent;
mod long;
pub mod parts;
pub mod plan;
pub mod profile;
pub mod prompt;
pub mod review;
pub mod rules;
pub mod text;
pub mod wording;

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize};

use crate::lang::{Lang, LetterCounts};
use crate::{CoreError, Result};

pub use analyze::Analysis;
pub use intent::{Audience, Intent};
pub use profile::{Limits, Profile, WriteSettings};
pub use rules::spelling::Speller;

use crate::structure::repair::looks_raw;
use crate::structure::{
    self, Format, Language, Languages, Paragraph, ParagraphChoice, breaks, paragraphs,
};
use text::{BlockKind, CharMap, Document, Shape};

/// Longest text the rules accept, in characters (data-model.md §1).
pub const MAX_CHARS: usize = crate::structure::MAX_CHARS;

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
    /// Only these categories run; `write.off` is not used then (specs/010-long-texts FR-013).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub only: Option<Vec<Category>>,
    /// Only these sections are checked (010 FR-017).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sections: Vec<parts::SectionRef>,
    /// The kind of file; without it the text is read as Markdown (011 FR-025).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<Format>,
    /// Only these paragraphs are checked; not together with `sections` (011 FR-004).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paragraphs: Vec<ParagraphChoice>,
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
            only: None,
            sections: Vec::new(),
            format: None,
            paragraphs: Vec::new(),
        }
    }

    /// How the text is read when it is, or is not, an email.
    pub fn shape(&self, email: bool) -> Shape {
        Shape {
            email,
            format: self.format.unwrap_or_default(),
        }
    }

    /// Whether only a part of the text is checked.
    pub fn is_partial(&self) -> bool {
        !self.sections.is_empty() || !self.paragraphs.is_empty()
    }

    /// Sections and paragraphs are two ways to choose the same thing.
    fn validate_choice(&self) -> Result<()> {
        if !self.sections.is_empty() && !self.paragraphs.is_empty() {
            return Err(CoreError::InvalidInput(
                "choose sections or paragraphs, not both".into(),
            ));
        }
        Ok(())
    }

    /// The settings of this run: with `only`, every other category is off.
    pub fn settings(&self, settings: &WriteSettings) -> WriteSettings {
        let mut s = settings.clone();
        if let Some(only) = &self.only {
            s.off = Category::ALL
                .iter()
                .copied()
                .filter(|c| {
                    !only.contains(c)
                        && !(*c == Category::LongParagraph
                            && only.contains(&Category::LongSentence))
                })
                .collect();
        } else if s.off.contains(&Category::LongSentence)
            && !s.off.contains(&Category::LongParagraph)
        {
            s.off.push(Category::LongParagraph);
            s.off.sort();
        }
        s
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
    // Only a name for `only` and `write.off`: its findings have the category `long_sentence`,
    // which also switches it (specs/011-text-structure FR-018).
    LongParagraph => "long_paragraph",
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

    /// The names of `all` for people: `long sentence` covers `long paragraph`.
    pub fn labels(all: &[Category]) -> String {
        let covered = all.contains(&Category::LongSentence);
        all.iter()
            .filter(|c| !(covered && **c == Category::LongParagraph))
            .map(|c| c.label())
            .collect::<Vec<_>>()
            .join(", ")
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

/// A place where a new paragraph could start; `at`: characters from 0.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParagraphBreak {
    pub at: usize,
    /// The first words of the sentence that would begin it.
    pub quote: String,
    pub reason: String,
}

impl ParagraphBreak {
    /// `A new paragraph could start at “The developer must …”: the text turns from …`
    pub fn advice(&self) -> String {
        let mut reason = self.reason.chars();
        let first = reason.next().map(char::to_lowercase);
        format!(
            "A new paragraph could start at “{}”: {}{}",
            self.quote,
            first.into_iter().flatten().collect::<String>(),
            reason.as_str()
        )
    }
}

/// Said with every check of a text that is not English (011 FR-020).
pub const PARAGRAPHS_ONLY: &str = "Only the paragraphs were checked. Style, spelling and grammar are \
                                   checked in English texts only.";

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
    /// Where new paragraphs could start in a too long one, at most three, the best one first
    /// (011 FR-018).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub breaks: Vec<ParagraphBreak>,
    /// A dismissed finding that is shown on request (CLI only).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    /// The section of its first place, for model findings of tone and grammar in a text read
    /// in several parts (specs/010-long-texts data-model §2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<usize>,
    /// The number of the paragraph of its first place, in a text of more than one paragraph
    /// (011 FR-003).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paragraph: Option<usize>,
    /// The heading above its first place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading: Option<String>,
}

/// Finds the paragraph and the heading of a place (011 FR-003).
pub(crate) struct Whereabouts {
    paragraphs: Vec<Paragraph>,
    headings: Vec<(text::Span, String)>,
}

impl Whereabouts {
    pub(crate) fn of(text: &str, format: Format) -> Self {
        let doc = &text::numbered(text, format);
        Self {
            paragraphs: doc.paragraphs(),
            headings: doc
                .blocks
                .iter()
                .filter(|b| b.kind == BlockKind::Heading)
                .map(|b| (b.span.clone(), doc.text[b.span.clone()].to_owned()))
                .filter(|(_, h)| h.contains(char::is_alphanumeric))
                .collect(),
        }
    }

    fn assumed(&self) -> usize {
        self.paragraphs.iter().filter(|p| p.assumed).count()
    }

    pub(crate) fn paragraph_at(&self, at: usize) -> Option<&Paragraph> {
        self.paragraphs.iter().find(|p| p.span.contains(&at))
    }

    /// Names the place of `f`, whose first place begins at byte `at`.
    pub(crate) fn name(&self, f: &mut Finding, at: usize) {
        if self.paragraphs.len() < 2 {
            return;
        }
        f.paragraph = self.paragraph_at(at).map(|p| p.number);
        f.heading = self
            .headings
            .iter()
            .rev()
            .find(|(s, _)| s.start <= at)
            .map(|(_, h)| h.clone());
    }
}

/// A check that did not run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Skipped {
    pub check: String,
    pub reason: String,
}

/// A chosen check that did not run, and why (010 data-model §4 Summary.not_run): `needs_ai`,
/// `whole_text`, `not_report`, `unreadable`, `cancelled`, `language`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotRun {
    pub check: String,
    pub reason: String,
}

/// A section that was read (010 data-model §4 Summary.sections); positions in characters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SectionRead {
    pub number: usize,
    pub heading: String,
    pub start: usize,
    pub end: usize,
}

/// A section that a check could not read (010 data-model §4 Summary.not_read): `unreadable`,
/// `cancelled`, `too_long`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotRead {
    pub number: usize,
    pub heading: String,
    /// The first paragraph of the part, where the text is read by paragraph.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paragraph: Option<usize>,
    pub check: String,
    pub reason: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    /// The language of a text that is not English, of which only the paragraphs are checked
    /// (011 FR-020).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lang: Option<String>,
    pub sentences: usize,
    pub words: usize,
    /// Flesch–Kincaid grade over the text, one decimal.
    #[serde(serialize_with = "one_decimal")]
    pub grade: f32,
    pub reading_secs: u32,
    #[serde(deserialize_with = "known_counts")]
    pub by_category: BTreeMap<Category, usize>,
    #[serde(serialize_with = "without_long_paragraph")]
    pub off: Vec<Category>,
    pub skipped: Vec<Skipped>,
    /// Dismissed findings left out (CLI only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hidden: Option<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_run: Vec<NotRun>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sections: Vec<SectionRead>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_read: Vec<NotRead>,
    /// The text looks like raw OCR output (specs/011-text-structure FR-014).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub looks_raw: bool,
    /// Paragraphs whose borders are not in the text, because a block has none (011 FR-008).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub assumed_paragraphs: usize,
}

/// Clients before 011 cannot read a list with a name they do not know.
fn without_long_paragraph<S: serde::Serializer>(
    off: &[Category],
    s: S,
) -> std::result::Result<S::Ok, S::Error> {
    s.collect_seq(off.iter().filter(|c| **c != Category::LongParagraph))
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MainMessage {
    pub quote: String,
    pub start: usize,
    pub end: usize,
    pub early: bool,
    /// A long text without headings: a message near the end is often not found (011 R8).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub uncertain: bool,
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
    #[serde(deserialize_with = "known_findings")]
    pub findings: Vec<Finding>,
    pub main_message: Option<MainMessage>,
    pub tone: Option<Tone>,
    pub model: Option<ModelRun>,
}

/// As `f32`, 1.1 would become 1.100000023841858 in a JSON value.
fn one_decimal<S: serde::Serializer>(v: &f32, s: S) -> std::result::Result<S::Ok, S::Error> {
    s.serialize_f64((f64::from(*v) * 10.0).round() / 10.0)
}

/// Reads findings from a server that may be newer: those of a category this version does not
/// know are left out instead of making the whole answer unreadable (additive rule, 003
/// FR-014).
pub(crate) fn known_findings<'de, D: Deserializer<'de>>(
    d: D,
) -> std::result::Result<Vec<Finding>, D::Error> {
    let all = Vec::<serde_json::Value>::deserialize(d)?;
    all.into_iter()
        .filter(|f| {
            f["category"]
                .as_str()
                .is_none_or(|c| c.parse::<Category>().is_ok())
        })
        .map(|f| serde_json::from_value(f).map_err(serde::de::Error::custom))
        .collect()
}

/// As [`known_findings`], for the counts.
fn known_counts<'de, D: Deserializer<'de>>(
    d: D,
) -> std::result::Result<BTreeMap<Category, usize>, D::Error> {
    let all = BTreeMap::<String, usize>::deserialize(d)?;
    Ok(all
        .into_iter()
        .filter_map(|(c, n)| Some((c.parse().ok()?, n)))
        .collect())
}

/// Takes out what belongs to categories that are off. The model part may come from a server
/// with other settings.
pub fn leave_out(
    off: &[Category],
    findings: &mut Vec<Finding>,
    main_message: &mut Option<MainMessage>,
    tone: &mut Option<Tone>,
) {
    let is_off = |c| off.contains(&c);
    findings.retain(|f| !is_off(f.category));
    if is_off(Category::MissingPart) && is_off(Category::MainMessage) {
        *main_message = None;
    }
    if is_off(Category::Tone) {
        *tone = None;
    }
}

fn by_category(findings: &[Finding]) -> BTreeMap<Category, usize> {
    let mut n = BTreeMap::new();
    for f in findings {
        *n.entry(f.category).or_default() += 1;
    }
    n
}

impl CheckResult {
    /// Names the chosen checks that need the model, when it is not asked. A text that is not
    /// English has them among those of its language already.
    pub fn without_model(&mut self, req: &CheckRequest) {
        if self.summary.lang.is_none() {
            self.summary.not_run.extend(needs_ai(req));
        }
    }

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
        self.summary.not_run.extend(a.not_run);
        self.summary.not_read.extend(a.not_read);
        self.summary.sections = a.sections;
        self.model = Some(model);
    }
}

/// Declines texts that the model cannot check: empty, too long, or not English (FR-006).
pub fn validate_text(text: &str) -> Result<()> {
    if is_english(language_of(text, Format::default())?) {
        return Ok(());
    }
    Err(CoreError::InvalidInput(
        "the AI check reads English texts; for this text there are: write check without --ai, \
         text structure, text repair, text breaks"
            .into(),
    ))
}

fn is_english(l: &Language) -> bool {
    l.code == Lang::En.as_str()
}

/// The language a text is checked in without a model; in others than English only its
/// paragraphs (011 FR-020). Declines texts that are empty, too long or in another language.
pub fn language_of(text: &str, format: Format) -> Result<&'static Language> {
    structure::validate(text)?;
    let languages = Languages::builtin();
    let letters = LetterCounts::of(text);
    let english =
        letters.of_lang(Lang::En) * 2 > letters.total() && !en::rules().is_other_language(text);
    let found = if english {
        languages.get(Lang::En.as_str())
    } else {
        languages
            .recognise_file(text, format)
            .filter(|l| !is_english(l))
    };
    found.ok_or_else(|| languages.not_supported())
}

/// The result of a check before anything was checked: the kind of text and its figures. For
/// a check with the model only.
pub fn empty_result(req: &CheckRequest, settings: &WriteSettings) -> Result<CheckResult> {
    validate_text(&req.text)?;
    let settings = &req.settings(settings);
    let profile = settings.profile_for(req.profile, req.intent, &req.text);
    let doc = Document::parse(&req.text, req.shape(profile == Profile::Email));
    let mut result = result_of(&doc, profile, req, settings);
    let format = req.shape(false).format;
    result.summary.looks_raw = looks_raw(&req.text, format, Languages::builtin());
    result.summary.assumed_paragraphs = Whereabouts::of(&req.text, format).assumed();
    Ok(result)
}

fn result_of(
    doc: &Document,
    profile: Profile,
    req: &CheckRequest,
    settings: &WriteSettings,
) -> CheckResult {
    let stats = doc.stats();
    CheckResult {
        profile,
        intent: req.intent,
        intent_proposed: false,
        audience: req.audience.unwrap_or(settings.audience),
        summary: Summary {
            sentences: stats.sentences,
            words: stats.words,
            grade: stats.grade,
            reading_secs: stats.reading_secs,
            off: settings.off.clone(),
            ..Summary::default()
        },
        findings: Vec::new(),
        main_message: None,
        tone: None,
        model: None,
    }
}

/// The figures of a text that is not English, and the checks that cannot read it (011 FR-020):
/// the rules and grammar, or the ones that were chosen.
fn other_language(
    s: &mut Summary,
    doc: &Document,
    lang: &Language,
    req: &CheckRequest,
    settings: &WriteSettings,
) {
    s.lang = Some(lang.code.to_owned());
    let words = breaks::words(doc.text, lang).round() as usize;
    s.sentences = doc
        .blocks
        .iter()
        .flat_map(|b| &b.sentences)
        .filter(|x| doc.text[x.span.clone()].contains(char::is_alphanumeric))
        .count();
    s.words = words;
    s.reading_secs = text::reading_secs(words);
    // There is no formula for them.
    s.grade = 0.0;
    s.not_run = Category::ALL
        .iter()
        .filter(|c| **c != Category::LongParagraph && !settings.off.contains(c))
        .filter(|c| {
            req.only.is_some() || **c == Category::Grammar || !plan::MODEL_CATEGORIES.contains(c)
        })
        .map(|c| NotRun {
            check: c.as_str().into(),
            reason: "language".into(),
        })
        .collect();
}

/// Chosen checks that need the model when the model part does not run (FR-014).
fn needs_ai(req: &CheckRequest) -> Vec<NotRun> {
    req.only
        .iter()
        .flatten()
        .filter(|c| plan::MODEL_CATEGORIES.contains(c))
        .map(|c| NotRun {
            check: c.as_str().into(),
            reason: "needs_ai".into(),
        })
        .collect()
}

/// Runs the rules over `req.text`. Needs no model and no network; the same text, settings
/// and dictionaries give the same result (FR-007).
pub fn check_rules(
    req: &CheckRequest,
    settings: &WriteSettings,
    speller: &Speller,
) -> Result<CheckResult> {
    let format = req.shape(false).format;
    let lang = language_of(&req.text, format)?;
    let english = is_english(lang);
    req.validate_choice()?;
    let settings = &req.settings(settings);
    let text = req.text.as_str();
    let profile = settings.profile_for(req.profile, req.intent, text);
    let doc = Document::parse(text, req.shape(profile == Profile::Email));
    let places = Whereabouts::of(text, format);
    // Chosen sections or paragraphs: only findings inside them (specs/010-long-texts FR-017,
    // specs/011-text-structure FR-004).
    let chosen: Option<Vec<text::Span>> = if !req.is_partial() {
        None
    } else if !req.paragraphs.is_empty() {
        let chosen = paragraphs::choose(&places.paragraphs, &req.paragraphs)?;
        Some(chosen.into_iter().map(|p| p.span.clone()).collect())
    } else {
        let all = parts::sections(&doc);
        let numbers = parts::choose(&all, text, &req.sections)?;
        Some(
            all.into_iter()
                .filter(|s| numbers.contains(&s.number))
                .map(|s| s.span)
                .collect(),
        )
    };

    let cx = rules::Context {
        doc: &doc,
        profile,
        limits: settings.limits(profile),
        lang: en::rules(),
    };
    let (mut raw, skipped) = if english {
        rules::run(&cx, speller)?
    } else {
        let mut raw = Vec::new();
        rules::paragraphs::check(&cx, &mut raw);
        (raw, Vec::new())
    };
    raw.retain(|f| !settings.off.contains(&f.check()));
    if let Some(chosen) = &chosen {
        raw.retain(|f| {
            f.places
                .first()
                .is_some_and(|p| chosen.iter().any(|s| s.contains(&p.start)))
        });
    }
    rules::paragraphs::resolve_body(&cx, &mut raw);
    rules::resolve_overlaps(&mut raw);
    rules::sort(&mut raw);

    let map = CharMap::new(text);
    let mut result = result_of(&doc, profile, req, settings);
    if !english {
        other_language(&mut result.summary, &doc, lang, req, settings);
    }
    result.summary.looks_raw = looks_raw(text, format, Languages::builtin());
    result.summary.assumed_paragraphs = places.assumed();
    result.findings = raw
        .into_iter()
        .enumerate()
        .map(|(i, f)| {
            let at = f.places.first().map(|p| p.start);
            let mut f = f.finding(format!("r{}", i + 1), Origin::Rule, text, &map);
            if let Some(at) = at {
                places.name(&mut f, at);
            }
            f
        })
        .collect();
    result.summary.by_category = by_category(&result.findings);
    // A check that is off was not missed.
    result.summary.skipped = skipped
        .into_iter()
        .filter(|s| !settings.off.iter().any(|c| c.as_str() == s.check))
        .collect();
    Ok(result)
}
