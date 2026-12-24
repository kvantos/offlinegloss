//! Evaluation set of the phrase finder (009 data-model.md §6; research R9), run by
//! `offlinegloss eval --only phrase`. Words are searched offline in the thesaurus; ideas and
//! sentences go to the model and through the checks, like in `phrase --ai`. The report has the
//! figures for SC-002–SC-004 and a rating sheet the maintainer fills in for SC-005 and SC-006.
//! Ideas and sentences for tuning prompts (`dev`) and the others (`held_out`) are kept apart.

use std::collections::BTreeMap;
use std::io::Write;

use serde::{Deserialize, Serialize};

use super::{Kind, Part, PhraseQuery, Register, ask_model, search_offline};
use crate::cancel::CancelFlag;
use crate::dict::registry::OpenDict;
use crate::llm::eval::{EvalHeader, EvalKind, SUMMARY_FORMAT, cell, median, opt};
use crate::llm::{LlmEngine, LlmError};
use crate::write::analyze::Check;
use crate::write::eval::{AnswerLine, Share};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Set {
    Dev,
    HeldOut,
}

impl Set {
    pub const ALL: [Set; 2] = [Set::Dev, Set::HeldOut];

    pub fn label(self) -> &'static str {
        match self {
            Set::Dev => "dev",
            Set::HeldOut => "held out",
        }
    }
}

/// A word with synonyms in `oewn-en`; `form` is an inflected form that must resolve to it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WordCase {
    pub word: String,
    #[serde(default)]
    pub form: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IdeaCase {
    pub idea: String,
    pub set: Set,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SentenceCase {
    pub sentence: String,
    pub word: String,
    pub set: Set,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PhraseEvalSet {
    pub version: u32,
    pub words: Vec<WordCase>,
    pub ideas: Vec<IdeaCase>,
    pub sentences: Vec<SentenceCase>,
}

pub fn eval_set() -> PhraseEvalSet {
    serde_json::from_str(include_str!("eval_phrase_v1.json")).expect("built-in phrase set")
}

// ------------------------------------------------------------------ running

/// One result shown to the user, as the rating sheet lists it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Row {
    pub kind: Kind,
    pub text: String,
    pub register: Register,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meaning: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub example: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub confirmed: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sentence: Option<String>,
}

/// What the model part gave for one idea or sentence.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ModelOutcome {
    pub ms: u64,
    /// An answer could be read (first or second try; SC-004).
    pub usable: bool,
    pub results: Vec<Row>,
    pub dropped_by: BTreeMap<&'static str, usize>,
    pub relabelled: usize,
    pub answers: Vec<AnswerLine>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// One line of the `.jsonl` file.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PhraseEvalItem {
    Word {
        word: String,
        query: String,
        /// Words with synonyms shown (left-out senses not counted).
        synonyms: usize,
        base_form: Option<String>,
        /// For an inflected form: it resolved to the word.
        #[serde(skip_serializing_if = "Option::is_none")]
        form_resolved: Option<bool>,
        ms: u64,
    },
    Idea {
        idea: String,
        set: Set,
        #[serde(flatten)]
        outcome: ModelOutcome,
    },
    Replace {
        sentence: String,
        word: String,
        set: Set,
        #[serde(flatten)]
        outcome: ModelOutcome,
    },
}

impl PhraseEvalItem {
    /// For the progress line.
    pub fn label(&self) -> String {
        match self {
            PhraseEvalItem::Word { query, .. } => format!("word \"{query}\""),
            PhraseEvalItem::Idea { idea, .. } => format!("idea \"{idea}\""),
            PhraseEvalItem::Replace { word, .. } => format!("sentence [{word}]"),
        }
    }

    pub fn ms(&self) -> u64 {
        match self {
            PhraseEvalItem::Word { ms, .. } => *ms,
            PhraseEvalItem::Idea { outcome, .. } | PhraseEvalItem::Replace { outcome, .. } => {
                outcome.ms
            }
        }
    }

    pub fn error(&self) -> Option<&str> {
        match self {
            PhraseEvalItem::Word { .. } => None,
            PhraseEvalItem::Idea { outcome, .. } | PhraseEvalItem::Replace { outcome, .. } => {
                outcome.error.as_deref()
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PhraseReport {
    pub header: EvalHeader,
    pub items: Vec<PhraseEvalItem>,
    pub planned: usize,
    pub incomplete: bool,
    /// No thesaurus was installed: the word items did not run.
    pub no_thesaurus: bool,
    /// No English dictionary was installed: nothing could be confirmed.
    pub no_dictionary: bool,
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

enum Job<'a> {
    Word(&'a WordCase),
    Idea(&'a IdeaCase),
    Replace(&'a SentenceCase),
}

/// Runs the phrase set: words in `thesauri`, ideas and sentences with `engine`, checked with
/// `dicts` (the English dictionaries). Each result is appended to `jsonl` as soon as it is
/// done; `stop` is checked between items.
#[allow(clippy::too_many_arguments)]
pub fn run(
    engine: &dyn LlmEngine,
    header: EvalHeader,
    set: &PhraseEvalSet,
    thesauri: &[OpenDict],
    dicts: &[OpenDict],
    stop: &CancelFlag,
    jsonl: &mut dyn Write,
    on_item: &mut dyn FnMut(usize, usize, &PhraseEvalItem),
) -> std::io::Result<PhraseReport> {
    let limit = header.limit;
    let words: Vec<&WordCase> = if thesauri.is_empty() {
        Vec::new()
    } else {
        set.words.iter().take(limit.unwrap_or(usize::MAX)).collect()
    };
    let ideas = first_of_each(&set.ideas, |c| c.set, limit);
    let sentences = first_of_each(&set.sentences, |c| c.set, limit);
    let planned = words.len() + ideas.len() + sentences.len();
    let mut report = PhraseReport {
        header,
        items: Vec::new(),
        planned,
        incomplete: false,
        no_thesaurus: thesauri.is_empty(),
        no_dictionary: dicts.is_empty(),
    };
    let jobs = words
        .into_iter()
        .map(Job::Word)
        .chain(ideas.into_iter().map(Job::Idea))
        .chain(sentences.into_iter().map(Job::Replace));
    for job in jobs {
        if stop.is_cancelled() {
            report.incomplete = true;
            break;
        }
        let item = match job {
            Job::Word(c) => run_word(thesauri, c),
            Job::Idea(c) => {
                let q = PhraseQuery::new(c.idea.clone());
                PhraseEvalItem::Idea {
                    idea: c.idea.clone(),
                    set: c.set,
                    outcome: run_model(engine, q, dicts),
                }
            }
            Job::Replace(c) => {
                let mut q = PhraseQuery::new(c.word.clone());
                q.sentence = Some(c.sentence.clone());
                PhraseEvalItem::Replace {
                    sentence: c.sentence.clone(),
                    word: c.word.clone(),
                    set: c.set,
                    outcome: run_model(engine, q, dicts),
                }
            }
        };
        serde_json::to_writer(&mut *jsonl, &item)?;
        jsonl.write_all(b"\n")?;
        jsonl.flush()?;
        on_item(report.items.len() + 1, planned, &item);
        report.items.push(item);
    }
    Ok(report)
}

fn run_word(thesauri: &[OpenDict], c: &WordCase) -> PhraseEvalItem {
    let started = std::time::Instant::now();
    let query = c.form.clone().unwrap_or_else(|| c.word.clone());
    let mut q = PhraseQuery::new(query.clone());
    q.kinds = vec![Kind::Synonym];
    let (synonyms, base_form) = match search_offline(&q, thesauri) {
        Ok(r) => (r.count(), r.base_form),
        Err(_) => (0, None),
    };
    PhraseEvalItem::Word {
        word: c.word.clone(),
        form_resolved: c.form.as_ref().map(|_| {
            base_form
                .as_deref()
                .is_some_and(|b| b.eq_ignore_ascii_case(&c.word))
        }),
        query,
        synonyms,
        base_form,
        ms: started.elapsed().as_millis() as u64,
    }
}

fn run_model(engine: &dyn LlmEngine, mut q: PhraseQuery, dicts: &[OpenDict]) -> ModelOutcome {
    q.parts = vec![Part::Model];
    let started = std::time::Instant::now();
    let result = ask_model(engine, &q, dicts, &CancelFlag::new());
    let ms = started.elapsed().as_millis() as u64;
    match result {
        Ok(part) => ModelOutcome {
            ms,
            usable: true,
            results: part
                .groups
                .iter()
                .flat_map(|g| {
                    g.results.iter().map(move |i| Row {
                        kind: g.kind,
                        text: i.text.clone(),
                        register: i.register,
                        meaning: i.meaning.clone(),
                        example: i.example.clone(),
                        confirmed: i.confirmed,
                        sentence: i.sentence.clone(),
                    })
                })
                .collect(),
            dropped_by: part.checked.dropped_by,
            relabelled: part.checked.relabelled,
            answers: part.answers.into_iter().map(AnswerLine::from).collect(),
            error: None,
        },
        Err(e) => {
            let (usable, answers) = match &e {
                LlmError::InvalidOutput { raw } => (
                    false,
                    vec![AnswerLine {
                        check: Check::Wordings.as_str(),
                        readable: false,
                        ms,
                        raw: raw.clone(),
                    }],
                ),
                _ => (false, Vec::new()),
            };
            ModelOutcome {
                ms,
                usable,
                results: Vec::new(),
                dropped_by: BTreeMap::new(),
                relabelled: 0,
                answers,
                error: Some(e.to_string()),
            }
        }
    }
}

// ------------------------------------------------------------------ figures

/// The figures of a run (data-model.md §6), also the `.summary.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PhraseSummary {
    pub format: u32,
    pub kind: EvalKind,
    pub header: EvalHeader,
    pub complete: bool,
    pub partial: bool,
    /// Words with at least one synonym (SC-002); `None` without a thesaurus.
    pub words: Option<Share>,
    /// Inflected forms that resolved to their word.
    pub forms: Option<Share>,
    /// Ideas and sentences with a readable answer (SC-004).
    pub usable: Share,
    /// Seconds per idea and per sentence (SC-003).
    pub idea_median_s: Option<f64>,
    pub idea_max_s: Option<f64>,
    pub replace_median_s: Option<f64>,
    pub replace_max_s: Option<f64>,
    /// Idioms, phrasal verbs and sayings shown that a dictionary lists.
    pub confirmed: Share,
    /// Results shown, ideas and sentences.
    pub idea_results: usize,
    pub replace_results: usize,
    pub dropped_by: BTreeMap<String, usize>,
    pub relabelled: usize,
}

pub fn summary(r: &PhraseReport) -> PhraseSummary {
    let (mut words, mut forms) = (Share::default(), Share::default());
    let (mut usable, mut confirmed) = (Share::default(), Share::default());
    let (mut idea_s, mut replace_s) = (Vec::new(), Vec::new());
    let (mut idea_results, mut replace_results) = (0, 0);
    let mut dropped_by: BTreeMap<String, usize> = BTreeMap::new();
    let mut relabelled = 0;
    for i in &r.items {
        let outcome = match i {
            PhraseEvalItem::Word {
                synonyms,
                form_resolved,
                ..
            } => {
                words.add(*synonyms > 0);
                if let Some(ok) = form_resolved {
                    forms.add(*ok);
                }
                continue;
            }
            PhraseEvalItem::Idea { outcome, .. } => {
                idea_results += outcome.results.len();
                idea_s.push(outcome.ms as f64 / 1000.0);
                outcome
            }
            PhraseEvalItem::Replace { outcome, .. } => {
                replace_results += outcome.results.len();
                replace_s.push(outcome.ms as f64 / 1000.0);
                outcome
            }
        };
        usable.add(outcome.usable);
        for row in &outcome.results {
            if let Some(c) = row.confirmed {
                confirmed.add(c);
            }
        }
        for (check, n) in &outcome.dropped_by {
            *dropped_by.entry((*check).to_owned()).or_default() += n;
        }
        relabelled += outcome.relabelled;
    }
    let max = |v: &[f64]| v.iter().copied().reduce(f64::max);
    PhraseSummary {
        format: SUMMARY_FORMAT,
        kind: EvalKind::Phrase,
        header: r.header.clone(),
        complete: !r.incomplete,
        partial: r.header.limit.is_some(),
        words: (!r.no_thesaurus).then_some(words),
        forms: (!r.no_thesaurus).then_some(forms),
        usable,
        idea_median_s: median(idea_s.clone()),
        idea_max_s: max(&idea_s),
        replace_median_s: median(replace_s.clone()),
        replace_max_s: max(&replace_s),
        confirmed,
        idea_results,
        replace_results,
        dropped_by,
        relabelled,
    }
}

fn seconds(s: Option<f64>) -> String {
    match s {
        Some(_) => format!("{} s", opt(s, 1)),
        None => "–".into(),
    }
}

/// Plain names of the checks in data-model.md §2.
fn check_label(check: &str) -> &str {
    match check {
        "repeat" => "repeat or the query itself",
        "padded" => "the query with words added",
        "incomplete" => "meaning, example or sentence missing",
        "changed_sentence" => "sentence changed outside the word",
        "register" => "other register than asked",
        "kind" => "kind not asked for",
        "unconfirmed_saying" => "saying no dictionary lists",
        "cap" => "over the limit per kind",
        other => other,
    }
}

pub fn render_summary(r: &PhraseReport) -> String {
    let s = summary(r);
    let none = || "– (no thesaurus installed)".to_owned();
    let mut rows = vec![
        (
            "Words with synonyms".to_owned(),
            s.words.map_or_else(none, |w| w.to_string()),
        ),
        (
            "Inflected forms resolved".to_owned(),
            s.forms.map_or_else(none, |w| w.to_string()),
        ),
        ("Usable answers".to_owned(), s.usable.to_string()),
        (
            "Time per idea, median / max".to_owned(),
            format!("{} / {}", seconds(s.idea_median_s), seconds(s.idea_max_s)),
        ),
        (
            "Time per sentence, median / max".to_owned(),
            format!(
                "{} / {}",
                seconds(s.replace_median_s),
                seconds(s.replace_max_s)
            ),
        ),
        (
            "Results shown, ideas / sentences".to_owned(),
            format!("{} / {}", s.idea_results, s.replace_results),
        ),
        (
            "Idioms, phrasal verbs, sayings confirmed".to_owned(),
            if r.no_dictionary {
                "– (no English dictionary installed)".to_owned()
            } else {
                s.confirmed.to_string()
            },
        ),
        (
            "Phrasal verbs relabelled".to_owned(),
            s.relabelled.to_string(),
        ),
    ];
    for (check, n) in &s.dropped_by {
        rows.push((format!("Dropped: {}", check_label(check)), n.to_string()));
    }
    let mut out = String::from("| Phrase finder | Result |\n|---|---|\n");
    for (label, v) in rows {
        out.push_str(&format!("| {label} | {v} |\n"));
    }
    out
}

fn register_cell(r: Register) -> &'static str {
    r.as_str()
}

/// The full Markdown report, with the rating sheet.
pub fn render_markdown(r: &PhraseReport) -> String {
    let h = &r.header;
    let run = match (r.incomplete, h.limit) {
        (true, _) => format!(
            "**incomplete**: stopped after {} of {} items",
            r.items.len(),
            r.planned
        ),
        (false, Some(n)) => format!("partial: first {n} items of each set (--limit)"),
        (false, None) => "complete".into(),
    };
    let mut out =
        String::from("# OfflineGloss phrase finder evaluation report\n\n| | |\n|---|---|\n");
    for (k, v) in [
        ("Model", format!("{} — {}", h.model_id, h.model_name)),
        ("Model version", h.model_version.clone()),
        (
            "File sha256",
            h.model_sha256.clone().unwrap_or_else(|| "unknown".into()),
        ),
        ("Phrase set", format!("v{}", h.eval_set)),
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

    let words: Vec<&PhraseEvalItem> = r
        .items
        .iter()
        .filter(|i| matches!(i, PhraseEvalItem::Word { .. }))
        .collect();
    if !words.is_empty() {
        out.push_str("\n## Words\n\n| Word | Query | Synonyms | Base form |\n|---|---|---|---|\n");
        for i in words {
            let PhraseEvalItem::Word {
                word,
                query,
                synonyms,
                base_form,
                form_resolved,
                ..
            } = i
            else {
                continue;
            };
            let base = match (base_form, form_resolved) {
                (_, Some(false)) => format!("**{}**", base_form.as_deref().unwrap_or("none")),
                (Some(b), _) => b.clone(),
                (None, _) => "–".into(),
            };
            let n = if *synonyms == 0 {
                "**0**".to_owned()
            } else {
                synonyms.to_string()
            };
            out.push_str(&format!(
                "| {} | {} | {n} | {} |\n",
                cell(word),
                cell(query),
                cell(&base)
            ));
        }
    }

    out.push_str(
        "\n## Rating sheet: ideas\n\nFill in yes or no. *Meaning*: the meaning given is right. \
         *Register*: the register is right. *Real*: the idiom, phrasal verb or saying exists \
         (for phrasings: it says the idea). SC-005: at least 80 % of the idioms and sayings \
         shown are real and have the meaning given.\n\n| Set | Idea | Kind | Text | Register | \
         Meaning given | Confirmed | Meaning | Register | Real |\n|---|---|---|---|---|---|---|\
         ---|---|---|\n",
    );
    for set in Set::ALL {
        for i in &r.items {
            let PhraseEvalItem::Idea {
                idea,
                set: s,
                outcome,
            } = i
            else {
                continue;
            };
            if *s != set {
                continue;
            }
            if let Some(e) = &outcome.error {
                out.push_str(&format!(
                    "| {} | {} | **error:** {} | | | | | | | |\n",
                    set.label(),
                    cell(idea),
                    cell(e)
                ));
                continue;
            }
            if outcome.results.is_empty() {
                out.push_str(&format!(
                    "| {} | {} | nothing passed the checks | | | | | | | |\n",
                    set.label(),
                    cell(idea)
                ));
            }
            for row in &outcome.results {
                let confirmed = match row.confirmed {
                    Some(true) => "yes",
                    Some(false) => "no",
                    None => "–",
                };
                out.push_str(&format!(
                    "| {} | {} | {} | {} | {} | {} | {confirmed} | | | |\n",
                    set.label(),
                    cell(idea),
                    row.kind.as_str(),
                    cell(&row.text),
                    register_cell(row.register),
                    cell(row.meaning.as_deref().unwrap_or("")),
                ));
            }
        }
    }

    out.push_str(
        "\n## Rating sheet: sentences\n\nFill in yes or no. *Fits*: the sentence reads well and \
         keeps its meaning with the replacement. Only replacements that changed nothing else \
         are listed (checked). SC-006: at least 80 % fit.\n\n| Set | Word | Text | Register | \
         Sentence | Fits |\n|---|---|---|---|---|---|\n",
    );
    for set in Set::ALL {
        for i in &r.items {
            let PhraseEvalItem::Replace {
                sentence,
                word,
                set: s,
                outcome,
            } = i
            else {
                continue;
            };
            if *s != set {
                continue;
            }
            if let Some(e) = &outcome.error {
                out.push_str(&format!(
                    "| {} | {} | **error:** {} | | {} | |\n",
                    set.label(),
                    cell(word),
                    cell(e),
                    cell(sentence)
                ));
                continue;
            }
            if outcome.results.is_empty() {
                out.push_str(&format!(
                    "| {} | {} | nothing passed the checks | | {} | |\n",
                    set.label(),
                    cell(word),
                    cell(sentence)
                ));
            }
            for row in &outcome.results {
                out.push_str(&format!(
                    "| {} | {} | {} | {} | {} | |\n",
                    set.label(),
                    cell(word),
                    cell(&row.text),
                    register_cell(row.register),
                    cell(row.sentence.as_deref().unwrap_or("")),
                ));
            }
        }
    }
    out
}
