//! The writing evaluation set (research R10): synthetic texts with planted problems. The
//! expected rule findings are checked in CI; `eval --only write` scores a model on the rest.
//! The texts for tuning prompts (`dev`) and the others (`held_out`) are always shown apart.

use std::collections::BTreeSet;
use std::io::Write;
use std::ops::Range;

use serde::{Deserialize, Serialize};

use super::analyze::{Answer, Check, Checked, analyze, corrections, parse_intent};
use super::intent::{Audience, Intent};
use super::prompt::{self, GRAMMAR_BATCH};
use super::{Category, CheckRequest, WriteSettings, wording};
use crate::cancel::CancelFlag;
use crate::llm::eval::{EvalHeader, EvalKind, cell, median, opt, rate};
use crate::llm::{GenRequest, LlmEngine, LlmError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Set {
    /// Prompts are tuned on these.
    Dev,
    HeldOut,
    /// Reports of 10,000 to 30,000 characters, read in parts (specs/010-long-texts FR-028).
    Long,
    /// The same reports without their headings (specs/011-text-structure SC-001, SC-002).
    /// Not in the file: made by [`without_headings`].
    LongPlain,
}

impl Set {
    pub const ALL: [Set; 4] = [Set::Dev, Set::HeldOut, Set::Long, Set::LongPlain];

    pub fn label(self) -> &'static str {
        match self {
            Set::Dev => "dev",
            Set::HeldOut => "held out",
            Set::Long => "long",
            Set::LongPlain => "long without headings",
        }
    }
}

/// A rule finding a person would expect.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Expected {
    pub rule: String,
    /// The first words of its place; empty = the whole text.
    pub at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct EvalText {
    pub id: String,
    pub set: Set,
    pub intent: Intent,
    pub audience: Audience,
    /// Names of required parts the text does not have.
    pub missing: Vec<String>,
    pub tone_fits: bool,
    pub main_message_early: bool,
    /// Whether a note about contractions is expected.
    #[serde(default)]
    pub contractions: bool,
    pub rules: Vec<Expected>,
    pub text: String,
    /// Headings of sections that say the same (long texts).
    #[serde(default)]
    pub overlaps: Vec<[String; 2]>,
    /// Sentences with a planted tone problem (long texts).
    #[serde(default)]
    pub planted_tone: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct WriteEvalSet {
    pub version: u32,
    pub texts: Vec<EvalText>,
    pub grammar: Vec<GrammarSentence>,
    pub wordings: Vec<WordingCase>,
    pub overlaps: Vec<OverlapCase>,
}

/// A report with several sections.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct OverlapCase {
    pub id: String,
    pub set: Set,
    /// Headings of the two sections that say the same, in the order of the text.
    pub overlap: Option<[String; 2]>,
    pub text: String,
}

/// A sentence with a problem; a person rates the wordings (SC-006).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct WordingCase {
    pub set: Set,
    pub audience: Audience,
    pub problem: String,
    /// As in [`wording::wordings`].
    #[serde(default)]
    pub needs_fact: bool,
    pub sentence: String,
}

/// A sentence with one planted grammar mistake, or a correct one.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct GrammarSentence {
    pub sentence: String,
    pub error: bool,
}

pub fn eval_set() -> WriteEvalSet {
    serde_json::from_str(include_str!("eval_write_v1.json")).expect("built-in writing set")
}

/// A long text without its headings, and what stood under each of them: the characters of
/// the new text and the heading.
pub fn without_headings(t: &EvalText) -> (EvalText, Sections) {
    let mut out = String::new();
    let mut sections: Sections = Vec::new();
    let mut heading = String::new();
    for block in t.text.split("\n\n").filter(|b| !b.trim().is_empty()) {
        if let Some(h) = block.strip_prefix('#') {
            heading = h.trim_start_matches('#').trim().to_owned();
            continue;
        }
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        let start = out.chars().count();
        out.push_str(block);
        let end = out.chars().count();
        match sections.last_mut() {
            Some((r, h)) if *h == heading => r.end = end,
            _ => sections.push((start..end, heading.clone())),
        }
    }
    let plain = EvalText {
        id: format!("{}-plain", t.id),
        set: Set::LongPlain,
        text: out,
        ..t.clone()
    };
    (plain, sections)
}

/// Characters of a text and the heading they belong to.
pub type Sections = Vec<(Range<usize>, String)>;

// ------------------------------------------------------------------ running

/// One generation in the `.jsonl` file.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AnswerLine {
    pub check: &'static str,
    pub readable: bool,
    pub ms: u64,
    pub raw: String,
}

impl From<Answer> for AnswerLine {
    fn from(a: Answer) -> Self {
        Self {
            check: a.check.as_str(),
            readable: a.readable,
            ms: a.ms,
            raw: a.raw,
        }
    }
}

/// What the model part said about one text, next to what is expected.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TextResult {
    pub id: String,
    pub set: Set,
    pub intent: Intent,
    pub proposed: Option<Intent>,
    pub words: usize,
    pub missing_expected: Vec<String>,
    /// `None` when the answer could not be read.
    pub missing_found: Option<Vec<String>>,
    pub tone_expected: bool,
    pub tone_fits: Option<bool>,
    /// The words and the label of a tone finding.
    pub tone_finding: Option<String>,
    pub early_expected: bool,
    pub early: Option<bool>,
    pub contractions_expected: bool,
    pub contractions: bool,
    /// The texts are in correct English: every correction is wrong.
    pub grammar: Vec<String>,
    /// Checks without a usable answer, also after the second try.
    pub skipped: Vec<String>,
    /// Long texts: the repeated pairs expected and found (headings), and per planted tone
    /// sentence whether a tone finding is in it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub overlaps_expected: Vec<[String; 2]>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub overlaps_found: Vec<[String; 2]>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub planted_tone_found: Vec<bool>,
    pub answers: Vec<AnswerLine>,
    /// Time of the whole model part, the intent included.
    pub ms: u64,
    pub error: Option<String>,
}

/// One grammar sentence and what came back.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GrammarResult {
    pub sentence: String,
    pub error: bool,
    pub corrected: Option<String>,
}

/// One line of the `.jsonl` file.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WriteItem {
    Text(Box<TextResult>),
    Grammar {
        sentences: Vec<GrammarResult>,
        answers: Vec<AnswerLine>,
        ms: u64,
        error: Option<String>,
    },
    Overlap {
        id: String,
        set: Set,
        expected: Option<[String; 2]>,
        /// What a user would see.
        found: Option<[String; 2]>,
        answers: Vec<AnswerLine>,
        ms: u64,
        error: Option<String>,
    },
    Wording {
        set: Set,
        problem: String,
        sentence: String,
        /// What a user would see.
        suggestions: Vec<String>,
        answers: Vec<AnswerLine>,
        ms: u64,
        error: Option<String>,
    },
}

impl WriteItem {
    /// For progress lines.
    pub fn label(&self) -> String {
        match self {
            WriteItem::Text(t) => format!("{} ({})", t.id, t.intent.as_str()),
            WriteItem::Grammar { sentences, .. } => format!("{} sentences", sentences.len()),
            WriteItem::Overlap { id, .. } => format!("{id} (sections)"),
            WriteItem::Wording { .. } => "wordings".into(),
        }
    }

    pub fn ms(&self) -> u64 {
        match self {
            WriteItem::Text(t) => t.ms,
            WriteItem::Grammar { ms, .. }
            | WriteItem::Overlap { ms, .. }
            | WriteItem::Wording { ms, .. } => *ms,
        }
    }

    pub fn error(&self) -> Option<&str> {
        match self {
            WriteItem::Text(t) => t.error.as_deref(),
            WriteItem::Grammar { error, .. }
            | WriteItem::Overlap { error, .. }
            | WriteItem::Wording { error, .. } => error.as_deref(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WriteReport {
    pub header: EvalHeader,
    pub items: Vec<WriteItem>,
    pub planned: usize,
    pub incomplete: bool,
}

/// The cases of a run: all, or the first `limit` of each set.
fn first_of_each<T>(all: &[T], set_of: impl Fn(&T) -> Set, limit: Option<usize>) -> Vec<&T> {
    let mut out = Vec::new();
    for s in Set::ALL {
        let of_set = all.iter().filter(|t| set_of(t) == s);
        out.extend(of_set.take(limit.unwrap_or(usize::MAX)));
    }
    out
}

/// Batches of grammar sentences that mix correct and wrong ones.
fn batches(set: &WriteEvalSet, limit: Option<usize>) -> Vec<Vec<&GrammarSentence>> {
    let n = set.grammar.len().div_ceil(GRAMMAR_BATCH);
    (0..n)
        .take(limit.unwrap_or(usize::MAX))
        .map(|i| set.grammar.iter().skip(i).step_by(n).collect())
        .collect()
}

/// Runs the writing set. Each result is appended to `jsonl` as soon as it is done; `stop` is
/// checked between items, like in the translation set.
pub fn run(
    engine: &dyn LlmEngine,
    header: EvalHeader,
    set: &WriteEvalSet,
    stop: &CancelFlag,
    jsonl: &mut dyn Write,
    on_item: &mut dyn FnMut(usize, usize, &WriteItem),
) -> std::io::Result<WriteReport> {
    let texts = first_of_each(&set.texts, |t| t.set, header.limit);
    let plain: Vec<_> = texts
        .iter()
        .filter(|t| t.set == Set::Long)
        .map(|t| without_headings(t))
        .collect();
    let overlaps = first_of_each(&set.overlaps, |t| t.set, header.limit);
    let batches = batches(set, header.limit);
    let wordings = &set.wordings[..header.limit.unwrap_or(usize::MAX).min(set.wordings.len())];
    let planned = texts.len() + plain.len() + overlaps.len() + batches.len() + wordings.len();
    let mut report = WriteReport {
        header,
        items: Vec::new(),
        planned,
        incomplete: false,
    };
    let jobs = texts
        .into_iter()
        .map(Job::Text)
        .chain(plain.iter().map(|(t, s)| Job::Plain(t, s)))
        .chain(overlaps.into_iter().map(Job::Overlap))
        .chain(batches.into_iter().map(Job::Grammar))
        .chain(wordings.iter().map(Job::Wording));
    for job in jobs {
        if stop.is_cancelled() {
            report.incomplete = true;
            break;
        }
        let item = match job {
            Job::Text(t) => WriteItem::Text(Box::new(run_text(engine, t, None))),
            Job::Plain(t, s) => WriteItem::Text(Box::new(run_text(engine, t, Some(s)))),
            Job::Overlap(c) => run_overlap(engine, c),
            Job::Grammar(b) => run_grammar(engine, &b),
            Job::Wording(c) => run_wording(engine, c),
        };
        serde_json::to_writer(&mut *jsonl, &item)?;
        jsonl.write_all(b"\n")?;
        jsonl.flush()?;
        on_item(report.items.len() + 1, planned, &item);
        report.items.push(item);
    }
    Ok(report)
}

enum Job<'a> {
    Text(&'a EvalText),
    Plain(&'a EvalText, &'a Sections),
    Overlap(&'a OverlapCase),
    Grammar(Vec<&'a GrammarSentence>),
    Wording(&'a WordingCase),
}

/// One greedy generation outside [`analyze`].
fn ask(
    engine: &dyn LlmEngine,
    check: Check,
    req: &GenRequest,
    readable: impl Fn(&str) -> bool,
) -> Result<Answer, LlmError> {
    let started = std::time::Instant::now();
    let out = engine.generate(req, &CancelFlag::new(), &mut |_| {})?;
    Ok(Answer {
        check,
        readable: readable(&out.text),
        raw: out.text,
        ms: started.elapsed().as_millis() as u64,
    })
}

/// The intent is asked for, then the other checks run with the right one, so that a wrong
/// proposal does not hide how well the parts are found. `sections`: of a text whose headings
/// were taken out; its sentences are those of the text with headings, so grammar is not asked
/// again.
fn run_text(engine: &dyn LlmEngine, t: &EvalText, sections: Option<&Sections>) -> TextResult {
    let started = std::time::Instant::now();
    let mut r = TextResult {
        id: t.id.clone(),
        set: t.set,
        intent: t.intent,
        proposed: None,
        words: t.text.split_whitespace().count(),
        missing_expected: t.missing.clone(),
        missing_found: None,
        tone_expected: t.tone_fits,
        tone_fits: None,
        tone_finding: None,
        early_expected: t.main_message_early,
        early: None,
        contractions_expected: t.contractions,
        contractions: false,
        grammar: Vec::new(),
        skipped: Vec::new(),
        overlaps_expected: t.overlaps.clone(),
        overlaps_found: Vec::new(),
        planted_tone_found: Vec::new(),
        answers: Vec::new(),
        ms: 0,
        error: None,
    };
    // A long text: the intent from its opening, as the check does.
    let for_intent: String = if t.text.chars().count() > super::analyze::SINGLE_REQUEST_CHARS {
        t.text.chars().take(super::parts::OPENING_CHARS).collect()
    } else {
        t.text.clone()
    };
    let req = CheckRequest {
        intent: Some(t.intent),
        audience: Some(t.audience),
        only: sections.map(|_| {
            let mut all = super::plan::MODEL_CATEGORIES.to_vec();
            all.retain(|c| *c != Category::Grammar);
            all
        }),
        ..CheckRequest::new(t.text.clone())
    };
    let result = ask(engine, Check::Intent, &prompt::intent(&for_intent), |raw| {
        parse_intent(raw).is_some()
    })
    .and_then(|intent| {
        r.proposed = parse_intent(&intent.raw);
        if r.proposed.is_none() {
            r.skipped.push(Check::Intent.as_str().into());
        }
        r.answers.push(intent.into());
        analyze(
            engine,
            &req,
            &WriteSettings::default(),
            &CancelFlag::new(),
            &mut |_| {},
        )
    });
    match result {
        Ok(a) => {
            r.skipped.extend(a.skipped.into_iter().map(|s| s.check));
            let of = |c: Category| a.findings.iter().filter(move |f| f.category == c);
            if !r.skipped.iter().any(|s| s == Check::Parts.as_str()) {
                r.missing_found = Some(of(Category::MissingPart).map(|f| f.rule.clone()).collect());
            }
            r.early = a.main_message.map(|m| m.early);
            r.tone_fits = a.tone.map(|t| t.fits);
            r.contractions = of(Category::Tone).any(|f| f.rule == "contractions");
            r.tone_finding = of(Category::Tone)
                .find(|f| f.rule != "contractions")
                .map(|f| format!("{}: {}", f.rule, f.places[0].quote));
            r.grammar = of(Category::Grammar)
                .map(|f| format!("{} → {}", f.places[0].quote, f.suggestions[0]))
                .collect();
            let heading_at = |at: usize| {
                if let Some(s) = sections {
                    let found = s.iter().find(|(r, _)| r.contains(&at));
                    return found.map(|(_, h)| h.clone()).unwrap_or_default();
                }
                a.sections
                    .iter()
                    .find(|s| s.start <= at && at < s.end)
                    .map(|s| s.heading.clone())
                    .unwrap_or_default()
            };
            r.overlaps_found = a
                .findings
                .iter()
                .filter(|f| f.rule == "overlap" && f.places.len() == 2)
                .map(|f| [heading_at(f.places[0].start), heading_at(f.places[1].start)])
                .collect();
            let tone_quotes: Vec<&str> = of(Category::Tone)
                .filter(|f| f.rule != "contractions")
                .flat_map(|f| f.places.iter().map(|p| p.quote.as_str()))
                .collect();
            r.planted_tone_found = t
                .planted_tone
                .iter()
                .map(|s| tone_quotes.iter().any(|q| !q.is_empty() && s.contains(q)))
                .collect();
            r.answers
                .extend(a.answers.into_iter().map(AnswerLine::from));
        }
        Err(e) => r.error = Some(e.to_string()),
    }
    r.ms = started.elapsed().as_millis() as u64;
    r
}

fn run_overlap(engine: &dyn LlmEngine, c: &OverlapCase) -> WriteItem {
    let checked = Checked::new(&c.text, false);
    let answer = ask(engine, Check::Overlap, &prompt::overlap(&c.text), |raw| {
        checked.overlap(raw).is_some()
    });
    let (answers, error) = match answer {
        Ok(a) => (vec![a], None),
        Err(e) => (Vec::new(), Some(e.to_string())),
    };
    WriteItem::Overlap {
        id: c.id.clone(),
        set: c.set,
        expected: c.overlap.clone(),
        found: answers
            .first()
            .and_then(|a| checked.overlap(&a.raw)?)
            .map(|o| o.headings),
        ms: answers.iter().map(|a| a.ms).sum(),
        answers: answers.into_iter().map(AnswerLine::from).collect(),
        error,
    }
}

fn run_grammar(engine: &dyn LlmEngine, batch: &[&GrammarSentence]) -> WriteItem {
    let sentences: Vec<&str> = batch.iter().map(|s| s.sentence.as_str()).collect();
    let answer = ask(
        engine,
        Check::Grammar,
        &prompt::grammar(&sentences),
        |raw| corrections(&sentences, raw).is_some(),
    );
    let (answers, error) = match answer {
        Ok(a) => (vec![a], None),
        Err(e) => (Vec::new(), Some(e.to_string())),
    };
    let found = answers
        .first()
        .and_then(|a| corrections(&sentences, &a.raw))
        .unwrap_or_default();
    WriteItem::Grammar {
        sentences: batch
            .iter()
            .enumerate()
            .map(|(i, s)| GrammarResult {
                sentence: s.sentence.clone(),
                error: s.error,
                corrected: found
                    .iter()
                    .find(|c| c.index == i)
                    .map(|c| c.corrected.clone()),
            })
            .collect(),
        ms: answers.iter().map(|a| a.ms).sum(),
        answers: answers.into_iter().map(AnswerLine::from).collect(),
        error,
    }
}

fn run_wording(engine: &dyn LlmEngine, c: &WordingCase) -> WriteItem {
    let place = super::Place {
        start: 0,
        end: c.sentence.chars().count(),
        quote: c.sentence.clone(),
    };
    let result = wording::wordings(
        engine,
        &c.sentence,
        &place,
        Some(&c.problem),
        c.needs_fact,
        c.audience,
        &CancelFlag::new(),
    );
    let (suggestions, answers, error) = match result {
        Ok(w) => (w.suggestions, w.answers, None),
        Err(e) => (Vec::new(), Vec::new(), Some(e.to_string())),
    };
    WriteItem::Wording {
        set: c.set,
        problem: c.problem.clone(),
        sentence: c.sentence.clone(),
        suggestions,
        ms: answers.iter().map(|a| a.ms).sum(),
        answers: answers.into_iter().map(AnswerLine::from).collect(),
        error,
    }
}

// ------------------------------------------------------------------ figures

/// `n` of `of`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Share {
    pub n: usize,
    pub of: usize,
}

impl Share {
    pub(crate) fn add(&mut self, yes: bool) {
        self.n += usize::from(yes);
        self.of += 1;
    }
}

impl std::fmt::Display for Share {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&rate(self.n, self.of))
    }
}

/// The figures of one set of texts (SC-003).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetFigures {
    pub set: Set,
    pub texts: usize,
    /// Missing parts that were reported.
    pub missing: Share,
    /// Parts reported as missing that are in the text.
    pub false_parts: usize,
    /// Complete texts with a false missing part.
    pub complete_with_false: Share,
    /// The judgement "fits" or "does not fit" is right.
    pub tone: Share,
    /// The place of the main message is right, of the texts where it was found.
    pub main_message: Share,
    pub intent: Share,
    pub contractions: Share,
    /// Wrong corrections in these texts, which are in correct English.
    pub false_grammar: usize,
    /// Long texts: planted repeated pairs found, pairs found that were not planted, and
    /// planted tone sentences found.
    #[serde(default)]
    pub pairs: Share,
    #[serde(default)]
    pub false_pairs: usize,
    #[serde(default)]
    pub tone_planted: Share,
    /// Long texts whose main message comes late: found, and called late (011 R8).
    #[serde(default)]
    pub late_message: Share,
    pub median_ms: Option<u64>,
}

/// `<stem>.summary.json` of a writing run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WriteSummary {
    pub format: u32,
    /// `write`; the summaries of 007 have no kind.
    pub kind: EvalKind,
    pub header: EvalHeader,
    pub complete: bool,
    /// `--limit` was given.
    pub partial: bool,
    pub sets: Vec<SetFigures>,
    /// Wrong sentences that were corrected.
    pub grammar_found: Share,
    /// Correct sentences that were changed.
    pub grammar_false: Share,
    /// Answers that could be read (SC-005).
    pub usable: Share,
    /// Reports with repeated sections where these sections were named.
    #[serde(default)]
    pub overlap_found: Share,
    /// Reports without repeated sections where some were named.
    #[serde(default)]
    pub overlap_false: Share,
    /// Places with at least one wording; a person judges whether it is better (SC-006).
    #[serde(default)]
    pub wordings: Share,
    /// The longest text and the time for it (SC-004).
    pub longest: Option<Longest>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Longest {
    pub id: String,
    pub words: usize,
    pub ms: u64,
}

fn set_figures(set: Set, results: &[&TextResult]) -> Option<SetFigures> {
    let results: Vec<_> = results.iter().filter(|t| t.set == set).collect();
    if results.is_empty() {
        return None;
    }
    let mut f = SetFigures {
        set,
        texts: results.len(),
        missing: Share::default(),
        false_parts: 0,
        complete_with_false: Share::default(),
        tone: Share::default(),
        main_message: Share::default(),
        intent: Share::default(),
        contractions: Share::default(),
        false_grammar: 0,
        pairs: Share::default(),
        false_pairs: 0,
        tone_planted: Share::default(),
        late_message: Share::default(),
        median_ms: median(results.iter().map(|t| t.ms as f64).collect()).map(|m| m as u64),
    };
    for t in results {
        let want: BTreeSet<&str> = t.missing_expected.iter().map(String::as_str).collect();
        let said: BTreeSet<&str> = t
            .missing_found
            .iter()
            .flatten()
            .map(String::as_str)
            .collect();
        let wrong = said.difference(&want).count();
        f.missing.n += said.intersection(&want).count();
        f.missing.of += want.len();
        f.false_parts += wrong;
        if want.is_empty() {
            f.complete_with_false.add(wrong > 0);
        }
        f.tone.add(t.tone_fits == Some(t.tone_expected));
        if let Some(e) = t.early {
            f.main_message.add(e == t.early_expected);
        }
        if !t.early_expected {
            f.late_message.add(t.early == Some(false));
        }
        f.intent.add(t.proposed == Some(t.intent));
        f.contractions
            .add(t.contractions == t.contractions_expected);
        f.false_grammar += t.grammar.len();
        let same = |a: &[String; 2], b: &[String; 2]| {
            (a[0] == b[0] && a[1] == b[1]) || (a[0] == b[1] && a[1] == b[0])
        };
        for e in &t.overlaps_expected {
            f.pairs.add(t.overlaps_found.iter().any(|g| same(e, g)));
        }
        f.false_pairs += t
            .overlaps_found
            .iter()
            .filter(|g| !t.overlaps_expected.iter().any(|e| same(e, g)))
            .count();
        t.planted_tone_found
            .iter()
            .for_each(|y| f.tone_planted.add(*y));
    }
    Some(f)
}

pub fn summary(r: &WriteReport) -> WriteSummary {
    let results: Vec<&TextResult> = r
        .items
        .iter()
        .filter_map(|i| match i {
            WriteItem::Text(t) => Some(&**t),
            _ => None,
        })
        .collect();
    let mut wordings = Share::default();
    let (mut overlap_found, mut overlap_false) = (Share::default(), Share::default());
    let (mut found, mut wrong, mut usable) = (Share::default(), Share::default(), Share::default());
    for i in &r.items {
        let answers = match i {
            WriteItem::Text(t) => &t.answers,
            WriteItem::Grammar {
                sentences, answers, ..
            } => {
                for s in sentences {
                    let share = if s.error { &mut found } else { &mut wrong };
                    share.add(s.corrected.is_some());
                }
                answers
            }
            WriteItem::Overlap {
                expected,
                found,
                answers,
                ..
            } => {
                match expected {
                    Some(_) => overlap_found.add(found == expected),
                    None => overlap_false.add(found.is_some()),
                }
                answers
            }
            WriteItem::Wording {
                suggestions,
                answers,
                ..
            } => {
                wordings.add(!suggestions.is_empty());
                answers
            }
        };
        answers.iter().for_each(|a| usable.add(a.readable));
    }
    WriteSummary {
        format: crate::llm::eval::SUMMARY_FORMAT,
        kind: EvalKind::Write,
        header: r.header.clone(),
        complete: !r.incomplete,
        partial: r.header.limit.is_some(),
        sets: Set::ALL
            .into_iter()
            .filter_map(|s| set_figures(s, &results))
            .collect(),
        grammar_found: found,
        grammar_false: wrong,
        usable,
        overlap_found,
        overlap_false,
        wordings,
        longest: results.iter().max_by_key(|t| t.words).map(|t| Longest {
            id: t.id.clone(),
            words: t.words,
            ms: t.ms,
        }),
    }
}

fn seconds(ms: Option<u64>) -> String {
    match ms {
        Some(ms) => format!("{} s", opt(Some(ms as f64 / 1000.0), 1)),
        None => "–".into(),
    }
}

/// Rows of the summary and of a comparison: a label and one cell for this run.
fn rows(s: &WriteSummary) -> Vec<(String, String)> {
    let mut rows = Vec::new();
    for set in Set::ALL {
        let f = s.sets.iter().find(|f| f.set == set);
        let mut row = |label: &str, v: &dyn Fn(&SetFigures) -> String| {
            rows.push((
                format!("{label}, {}", set.label()),
                f.map_or_else(|| "–".into(), v),
            ));
        };
        row("Texts", &|f| f.texts.to_string());
        row("Missing parts found", &|f| f.missing.to_string());
        row("False missing parts", &|f| f.false_parts.to_string());
        row("Complete texts with a false part", &|f| {
            f.complete_with_false.to_string()
        });
        row("Tone judged right", &|f| f.tone.to_string());
        row("Main message placed right", &|f| f.main_message.to_string());
        row("Intent proposed right", &|f| f.intent.to_string());
        row("Contractions right", &|f| f.contractions.to_string());
        row("Wrong corrections in the texts", &|f| {
            f.false_grammar.to_string()
        });
        if matches!(set, Set::Long | Set::LongPlain) {
            row("Late main messages found", &|f| f.late_message.to_string());
            row("Planted tone problems found", &|f| {
                f.tone_planted.to_string()
            });
            row("Planted repeated sections found", &|f| f.pairs.to_string());
            row("False repeated pairs", &|f| f.false_pairs.to_string());
        }
        row("Median time per text", &|f| seconds(f.median_ms));
    }
    let mut row = |label: &str, v: String| rows.push((label.to_owned(), v));
    row("Grammar mistakes found", s.grammar_found.to_string());
    row("Correct sentences changed", s.grammar_false.to_string());
    row("Repeated sections found", s.overlap_found.to_string());
    row(
        "Reports with a false repetition",
        s.overlap_false.to_string(),
    );
    row("Places with a wording", s.wordings.to_string());
    row("Usable answers", s.usable.to_string());
    row(
        "Longest text",
        s.longest.as_ref().map_or_else(
            || "–".into(),
            |l| format!("{} in {} words", seconds(Some(l.ms)), l.words),
        ),
    );
    rows
}

pub fn render_summary(r: &WriteReport) -> String {
    let mut out = String::from("| Writing check | Result |\n|---|---|\n");
    for (label, v) in rows(&summary(r)) {
        out.push_str(&format!("| {label} | {v} |\n"));
    }
    out
}

/// The full Markdown report.
pub fn render_markdown(r: &WriteReport) -> String {
    let h = &r.header;
    let run = match (r.incomplete, h.limit) {
        (true, _) => format!(
            "**incomplete**: stopped after {} of {} items",
            r.items.len(),
            r.planned
        ),
        (false, Some(n)) => format!("partial: first {n} texts of each set (--limit)"),
        (false, None) => "complete".into(),
    };
    let mut out = String::from("# OfflineGloss writing evaluation report\n\n| | |\n|---|---|\n");
    for (k, v) in [
        ("Model", format!("{} — {}", h.model_id, h.model_name)),
        ("Model version", h.model_version.clone()),
        (
            "File sha256",
            h.model_sha256.clone().unwrap_or_else(|| "unknown".into()),
        ),
        ("Writing set", format!("v{}", h.eval_set)),
        ("Prompt version", h.prompt_version.to_string()),
        ("Threads", h.threads.to_string()),
        ("Context", h.context.to_string()),
        ("Device class", h.device_class.as_str().to_owned()),
        ("Date", h.date.clone()),
        ("Run", run),
    ] {
        out.push_str(&format!("| {k} | {} |\n", cell(&v)));
    }
    out.push_str("\n## Summary\n\n");
    out.push_str(&render_summary(r));

    out.push_str(
        "\n## Texts\n\n| ID | Set | Intent | Missing: expected | Missing: found | Tone | Main \
         message | Corrections (all wrong) | Time |\n|---|---|---|---|---|---|---|---|---|\n",
    );
    for i in &r.items {
        let WriteItem::Text(t) = i else { continue };
        if let Some(e) = &t.error {
            out.push_str(&format!(
                "| {} | {} | **error:** {} | | | | | | |\n",
                t.id,
                t.set.label(),
                cell(e)
            ));
            continue;
        }
        let intent = match t.proposed {
            Some(p) if p == t.intent => p.as_str().to_owned(),
            p => format!(
                "{} (**proposed {}**)",
                t.intent.as_str(),
                p.map_or("nothing", Intent::as_str)
            ),
        };
        let want = t.missing_expected.join(", ");
        let found = match &t.missing_found {
            Some(f)
                if f.iter().collect::<BTreeSet<_>>()
                    == t.missing_expected.iter().collect::<BTreeSet<_>>() =>
            {
                want.clone()
            }
            Some(f) => format!(
                "**{}**",
                if f.is_empty() {
                    "–".into()
                } else {
                    f.join(", ")
                }
            ),
            None => "**unreadable**".into(),
        };
        let mark = |ok: bool, v: &str| if ok { v.to_owned() } else { format!("**{v}**") };
        let tone = mark(
            t.tone_fits == Some(t.tone_expected),
            t.tone_finding.as_deref().unwrap_or("fits"),
        );
        let main = match t.early {
            Some(e) => mark(e == t.early_expected, if e { "early" } else { "late" }),
            None => "not found".into(),
        };
        out.push_str(&format!(
            "| {} | {} | {intent} | {want} | {found} | {} | {main} | {} | {} |\n",
            t.id,
            t.set.label(),
            cell(&tone),
            cell(&t.grammar.join("\n")),
            seconds(Some(t.ms)),
        ));
    }
    out.push_str(
        "\n## Repeated sections\n\n| ID | Set | Expected | Found | Time |\n|---|---|---|---|---|\n",
    );
    for i in &r.items {
        let WriteItem::Overlap {
            id,
            set,
            expected,
            found,
            ms,
            error,
            ..
        } = i
        else {
            continue;
        };
        let pair = |p: &Option<[String; 2]>| p.as_ref().map_or("–".into(), |p| p.join(" / "));
        let said = match error {
            Some(e) => format!("**error:** {e}"),
            None if found == expected => pair(found),
            None => format!("**{}**", pair(found)),
        };
        out.push_str(&format!(
            "| {id} | {} | {} | {} | {} |\n",
            set.label(),
            cell(&pair(expected)),
            cell(&said),
            seconds(Some(*ms)),
        ));
    }
    out.push_str("\n## Grammar\n\n| Sentence | Mistake | Corrected |\n|---|---|---|\n");
    for i in &r.items {
        let WriteItem::Grammar { sentences, .. } = i else {
            continue;
        };
        for s in sentences {
            out.push_str(&format!(
                "| {} | {} | {} |\n",
                cell(&s.sentence),
                if s.error { "yes" } else { "no" },
                cell(s.corrected.as_deref().unwrap_or("–")),
            ));
        }
    }
    out.push_str(
        "\n## Wordings\n\nRating: 1 when at least one wording keeps the meaning and is better than \
         the original, else 0.\n\n| # | Set | Problem | Original | Wordings | Rating |\n\
         |---|---|---|---|---|---|\n",
    );
    let mut n = 0;
    for i in &r.items {
        let WriteItem::Wording {
            set,
            problem,
            sentence,
            suggestions,
            error,
            ..
        } = i
        else {
            continue;
        };
        n += 1;
        let found = match error {
            Some(e) => format!("**error:** {e}"),
            None if suggestions.is_empty() => "–".into(),
            None => suggestions.join("\n"),
        };
        out.push_str(&format!(
            "| {n} | {} | {} | {} | {} | |\n",
            set.label(),
            cell(problem),
            cell(sentence),
            cell(&found),
        ));
    }
    out
}

/// Writing runs side by side.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WriteComparison {
    pub set_version: u32,
    pub models: Vec<WriteSummary>,
    /// A label, then one cell per model.
    pub rows: Vec<(String, Vec<String>)>,
}

/// Summaries of different versions of the set are refused.
pub fn compare(models: Vec<WriteSummary>) -> Result<WriteComparison, String> {
    let versions: BTreeSet<u32> = models.iter().map(|m| m.header.eval_set).collect();
    if versions.len() > 1 {
        let list: Vec<String> = versions.iter().map(|v| format!("v{v}")).collect();
        return Err(format!(
            "reports use different writing sets: {}",
            list.join(", ")
        ));
    }
    let cells: Vec<Vec<(String, String)>> = models.iter().map(rows).collect();
    let rows = match cells.first() {
        Some(first) => (0..first.len())
            .map(|i| {
                (
                    first[i].0.clone(),
                    cells.iter().map(|c| c[i].1.clone()).collect(),
                )
            })
            .collect(),
        None => Vec::new(),
    };
    Ok(WriteComparison {
        set_version: versions.first().copied().unwrap_or_default(),
        models,
        rows,
    })
}

/// The comparison table, also printed by `eval compare`.
pub fn render_comparison(c: &WriteComparison) -> String {
    let mut out = String::from("| Writing check |");
    for m in &c.models {
        out.push_str(&format!(" {} |", cell(&m.header.model_id)));
    }
    out.push_str(&format!("\n|---|{}\n", "---|".repeat(c.models.len())));
    for (label, cells) in &c.rows {
        out.push_str(&format!("| {label} | {} |\n", cells.join(" | ")));
    }
    out.push_str("| Prompt version |");
    for m in &c.models {
        out.push_str(&format!(" {} |", m.header.prompt_version));
    }
    out.push_str("\n| Run |");
    for m in &c.models {
        let run = match (m.complete, m.partial) {
            (false, _) => "incomplete",
            (true, true) => "partial",
            (true, false) => "complete",
        };
        out.push_str(&format!(" {run}, {} |", cell(&m.header.date)));
    }
    out.push('\n');
    out
}
