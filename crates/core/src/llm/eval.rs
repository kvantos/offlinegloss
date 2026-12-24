//! Evaluation set v1 and runner (FR-026, FR-027, SC-004; research R9): translations in all
//! six directions and word explanations, with timings and automatic checks, written as
//! JSON Lines (as items finish) and a Markdown report for a bilingual reviewer.

use std::io::Write;
use std::sync::Mutex;
use std::time::Instant;

use serde::{Deserialize, Serialize};

use super::explain::{ExplainRequest, ExplanationBody};
use super::translate::TranslateRequest;
use super::{
    GenOutcome, GenRequest, LlmEngine, LlmError, ModelInfo, ModelKind, PromptFormat, prompt,
    service,
};
use crate::cancel::CancelFlag;
use crate::dict::registry::OpenDict;
use crate::dict::render::body_to_text;
use crate::dict::{EntryBody, LookupQuery, lookup};
use crate::lang::{self, Lang};
use crate::sysmem::DeviceClass;

pub const EVAL_SET_VERSION: u32 = 1;

/// Translation directions, in report order.
pub const DIRECTIONS: [(Lang, Lang); 6] = [
    (Lang::Zh, Lang::En),
    (Lang::Zh, Lang::Ru),
    (Lang::En, Lang::Zh),
    (Lang::En, Lang::Ru),
    (Lang::Ru, Lang::Zh),
    (Lang::Ru, Lang::En),
];

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sentence {
    pub id: String,
    pub lang: Lang,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Word {
    pub id: String,
    pub lang: Lang,
    pub word: String,
    pub context: String,
    /// Fixed per word so runs stay comparable.
    pub explain_lang: Lang,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvalSet {
    pub version: u32,
    pub sentences: Vec<Sentence>,
    pub words: Vec<Word>,
}

impl EvalSet {
    /// The built-in set v1.
    pub fn v1() -> Self {
        serde_json::from_str(include_str!("eval_v1.json")).expect("valid built-in eval set")
    }

    /// [`EvalSet::items`] for a model of `kind`: a translation-only model gets translation
    /// items only (FR-015).
    pub fn items_for(
        &self,
        kind: ModelKind,
        only: Option<EvalKind>,
        limit: Option<usize>,
    ) -> Vec<EvalItem> {
        match kind {
            ModelKind::Translation => self.items(Some(EvalKind::Translate), limit),
            ModelKind::General => self.items(only, limit),
        }
    }

    /// Items in fixed order: translations by direction ([`DIRECTIONS`]), then words by
    /// language (zh, en, ru); `limit` takes the first N per direction and per language.
    pub fn items(&self, only: Option<EvalKind>, limit: Option<usize>) -> Vec<EvalItem> {
        let cap = limit.unwrap_or(usize::MAX);
        let mut items = Vec::new();
        if matches!(only, Some(EvalKind::Write | EvalKind::Phrase)) {
            return items;
        }
        if only != Some(EvalKind::Explain) {
            for (from, to) in DIRECTIONS {
                items.extend(
                    self.sentences
                        .iter()
                        .filter(|s| s.lang == from)
                        .take(cap)
                        .map(|s| EvalItem::Translate {
                            id: format!("{}>{to}", s.id),
                            from,
                            to,
                            text: s.text.clone(),
                        }),
                );
            }
        }
        if only != Some(EvalKind::Translate) {
            for l in [Lang::Zh, Lang::En, Lang::Ru] {
                items.extend(
                    self.words
                        .iter()
                        .filter(|w| w.lang == l)
                        .take(cap)
                        .map(|w| EvalItem::Explain {
                            id: w.id.clone(),
                            lang: w.lang,
                            word: w.word.clone(),
                            context: w.context.clone(),
                            explain_lang: w.explain_lang,
                        }),
                );
            }
        }
        items
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EvalKind {
    Translate,
    Explain,
    /// The writing set (`crate::write::eval`); it has its own items and report.
    Write,
    /// The phrase set (`crate::phrase::eval`); it has its own items and report.
    Phrase,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EvalItem {
    Translate {
        id: String,
        from: Lang,
        to: Lang,
        text: String,
    },
    Explain {
        id: String,
        lang: Lang,
        word: String,
        context: String,
        explain_lang: Lang,
    },
}

impl EvalItem {
    pub fn id(&self) -> &str {
        match self {
            EvalItem::Translate { id, .. } | EvalItem::Explain { id, .. } => id,
        }
    }
}

/// Report header (contracts/cli.md `eval`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvalHeader {
    pub model_id: String,
    pub model_name: String,
    /// Translation-only models have no word explanations (specs/007 FR-015).
    #[serde(default)]
    pub kind: ModelKind,
    pub model_version: String,
    pub model_sha256: Option<String>,
    pub eval_set: u32,
    pub prompt_version: u32,
    pub threads: u32,
    pub context: u32,
    pub device_class: DeviceClass,
    pub date: String,
    /// `--limit N` was given.
    pub limit: Option<usize>,
    pub only: Option<EvalKind>,
}

/// One line of the `.jsonl` file.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ItemResult {
    pub id: String,
    pub kind: EvalKind,
    /// `zh>en` for translations, the word's language for words.
    pub direction: String,
    pub input: String,
    pub context: Option<String>,
    /// Translation, or a one-line rendering of the explanation.
    pub output: String,
    /// Words: the explanation as in `explain --json`.
    pub explanation: Option<ExplanationBody>,
    pub ttft_ms: u64,
    pub total_ms: u64,
    pub tokens: u32,
    pub tokens_per_s: Option<f64>,
    pub in_target_lang: Option<bool>,
    pub structured: Option<bool>,
    /// The dictionary's first gloss appears among the senses (informational); `None` when
    /// the word is not in the installed dictionaries.
    pub matches_dictionary: Option<bool>,
    pub error: Option<String>,
    /// Filled in by the bilingual reviewer.
    pub rating: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EvalReport {
    pub header: EvalHeader,
    pub items: Vec<ItemResult>,
    /// Items planned for this run.
    pub planned: usize,
    /// Stopped by the user before all planned items were done.
    pub incomplete: bool,
}

/// Records what every generation of an item costs.
struct Metered<'a> {
    inner: &'a dyn LlmEngine,
    started: Instant,
    /// (first token since item start, tokens, generation time) per call.
    calls: Mutex<Vec<(u64, u32, u64)>>,
}

impl LlmEngine for Metered<'_> {
    fn model_info(&self) -> &ModelInfo {
        self.inner.model_info()
    }

    fn count_tokens(&self, text: &str) -> usize {
        self.inner.count_tokens(text)
    }

    fn generate(
        &self,
        req: &GenRequest,
        cancel: &CancelFlag,
        on_text: &mut dyn FnMut(&str),
    ) -> Result<GenOutcome, LlmError> {
        let call_start = Instant::now();
        let offset = call_start.duration_since(self.started).as_millis() as u64;
        let out = self.inner.generate(req, cancel, on_text)?;
        let gen_ms = call_start.elapsed().as_millis() as u64;
        self.calls.lock().unwrap().push((
            offset + out.ttft_ms,
            out.tokens,
            gen_ms.saturating_sub(out.ttft_ms),
        ));
        Ok(out)
    }
}

impl Metered<'_> {
    /// (ttft of the first call, total tokens, tokens/s after the first token).
    fn stats(&self) -> (u64, u32, Option<f64>) {
        let calls = self.calls.lock().unwrap();
        let ttft = calls.first().map_or(0, |c| c.0);
        let tokens: u32 = calls.iter().map(|c| c.1).sum();
        let after_first: u32 = calls.iter().map(|c| c.1.saturating_sub(1)).sum();
        let ms: u64 = calls.iter().map(|c| c.2).sum();
        let tps = (after_first > 0 && ms > 0).then(|| f64::from(after_first) * 1000.0 / ms as f64);
        (ttft, tokens, tps)
    }
}

/// Runs `items` in order. Each result is appended to `jsonl` as soon as it is done and
/// reported to `on_item(done, planned, result)`. `stop` is checked between items: the
/// current item always finishes (its generation is never cancelled by `stop`).
pub fn run(
    engine: &dyn LlmEngine,
    header: EvalHeader,
    items: &[EvalItem],
    dicts: &[OpenDict],
    stop: &CancelFlag,
    jsonl: &mut dyn Write,
    on_item: &mut dyn FnMut(usize, usize, &ItemResult),
) -> std::io::Result<EvalReport> {
    let never = CancelFlag::new();
    let max_part = header.device_class.max_part_tokens();
    let mut report = EvalReport {
        header,
        items: Vec::new(),
        planned: items.len(),
        incomplete: false,
    };
    for item in items {
        if stop.is_cancelled() {
            report.incomplete = true;
            break;
        }
        let metered = Metered {
            inner: engine,
            started: Instant::now(),
            calls: Mutex::new(Vec::new()),
        };
        let mut r = match item {
            EvalItem::Translate { id, from, to, text } => {
                let req = TranslateRequest {
                    text: text.clone(),
                    from: Some(*from),
                    to: *to,
                };
                let res = service::translate(&metered, &req, max_part, &never, &mut |_| {});
                let mut r = result(id, EvalKind::Translate, format!("{from}>{to}"), text, None);
                match res {
                    Ok(t) => {
                        r.in_target_lang = Some(lang::in_target_lang(&t.text, *to));
                        r.output = t.text;
                    }
                    Err(e) => r.error = Some(e.to_string()),
                }
                r
            }
            EvalItem::Explain {
                id,
                lang,
                word,
                context,
                explain_lang,
            } => {
                let req = ExplainRequest {
                    word: word.clone(),
                    context: Some(context.clone()),
                    lang: *explain_lang,
                    from: Some(*lang),
                };
                let hits = lookup::lookup(
                    dicts,
                    &LookupQuery {
                        lang: Some(*lang),
                        ..LookupQuery::new(word.clone())
                    },
                )
                .map(|r| r.hits)
                .unwrap_or_default();
                let mut r = result(id, EvalKind::Explain, lang.to_string(), word, Some(context));
                match service::explain(&metered, &req, &hits, &never) {
                    Ok(x) => {
                        r.output = explanation_line(&x.body);
                        r.structured = Some(matches!(x.body, ExplanationBody::Structured(_)));
                        r.matches_dictionary = x
                            .dictionary
                            .first()
                            .and_then(|h| first_gloss(&h.entry.body))
                            .map(|g| matches_gloss(&g, &x.body));
                        r.explanation = Some(x.body);
                    }
                    Err(e) => r.error = Some(e.to_string()),
                }
                r
            }
        };
        let total = metered.started.elapsed().as_millis() as u64;
        let (ttft, tokens, tps) = metered.stats();
        r.ttft_ms = ttft;
        r.total_ms = total;
        r.tokens = tokens;
        r.tokens_per_s = tps.map(|t| (t * 10.0).round() / 10.0);
        serde_json::to_writer(&mut *jsonl, &r)?;
        jsonl.write_all(b"\n")?;
        jsonl.flush()?;
        report.items.push(r);
        on_item(
            report.items.len(),
            report.planned,
            report.items.last().unwrap(),
        );
    }
    Ok(report)
}

fn result(
    id: &str,
    kind: EvalKind,
    direction: String,
    input: &str,
    context: Option<&str>,
) -> ItemResult {
    ItemResult {
        id: id.to_owned(),
        kind,
        direction,
        input: input.to_owned(),
        context: context.map(str::to_owned),
        output: String::new(),
        explanation: None,
        ttft_ms: 0,
        total_ms: 0,
        tokens: 0,
        tokens_per_s: None,
        in_target_lang: None,
        structured: None,
        matches_dictionary: None,
        error: None,
        rating: None,
    }
}

/// `lemma (pos): sense; sense` or the unstructured text.
pub fn explanation_line(body: &ExplanationBody) -> String {
    match body {
        ExplanationBody::Structured(s) => {
            format!("{} ({}): {}", s.lemma, s.pos, s.senses.join("; "))
        }
        ExplanationBody::Unstructured { text } => format!("(unstructured) {text}"),
    }
}

/// The first gloss of a dictionary entry, without numbering.
fn first_gloss(body: &EntryBody) -> Option<String> {
    let text = match body {
        EntryBody::Structured { senses, .. } => senses.first()?.gloss.clone(),
        other => body_to_text(other)
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())?
            .to_owned(),
    };
    let text = text.trim();
    let text = match text.split_once(['.', ')']) {
        Some((n, rest)) if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) => rest.trim(),
        _ => text,
    };
    Some(text.to_owned())
}

/// Some part of the gloss (split at `;` and `,`, parenthesized notes removed) appears in
/// one of the senses, ignoring case.
fn matches_gloss(gloss: &str, body: &ExplanationBody) -> bool {
    let ExplanationBody::Structured(s) = body else {
        return false;
    };
    let mut plain = String::new();
    let mut depth = 0u32;
    for c in gloss.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ if depth == 0 => plain.push(c),
            _ => {}
        }
    }
    let senses: Vec<String> = s.senses.iter().map(|x| x.to_lowercase()).collect();
    plain
        .split([';', ',', '；', '，'])
        .map(|p| p.trim().trim_start_matches("to ").to_lowercase())
        .filter(|p| p.chars().count() >= 2)
        .any(|p| senses.iter().any(|x| x.contains(&p)))
}

pub(crate) fn median(mut v: Vec<f64>) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    let n = v.len();
    Some(if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    })
}

pub(crate) fn rate(yes: usize, of: usize) -> String {
    match (yes * 100 + of / 2).checked_div(of) {
        Some(pct) => format!("{yes}/{of} ({pct}%)"),
        None => "–".into(),
    }
}

pub(crate) fn opt(v: Option<f64>, digits: usize) -> String {
    v.map_or_else(|| "–".into(), |x| format!("{x:.digits$}"))
}

fn flag(v: Option<bool>) -> &'static str {
    match v {
        Some(true) => "yes",
        Some(false) => "**no**",
        None => "–",
    }
}

/// Markdown table cell: pipes escaped, line breaks as `<br>`.
pub(crate) fn cell(s: &str) -> String {
    s.replace('|', "\\|")
        .replace("\r\n", "\n")
        .replace('\n', "<br>")
}

/// Per-direction figures of a run (specs/007 data-model.md §5 EvalSummary.directions).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DirectionSummary {
    /// `zh>en`
    pub direction: String,
    pub items: usize,
    pub in_target: usize,
    pub median_ttft_ms: Option<u64>,
    pub median_tokens_per_s: Option<f64>,
}

/// Per-language word figures (specs/007 data-model.md §5 EvalSummary.words).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WordSummary {
    pub lang: Lang,
    pub items: usize,
    pub structured: usize,
    /// Words whose dictionary gloss appears among the senses…
    pub matches: usize,
    /// …of the words found in the installed dictionaries.
    pub checked: usize,
    pub median_total_ms: Option<u64>,
}

/// `<stem>.summary.json` (specs/007 data-model.md §5 EvalSummary), read by `eval compare`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvalSummary {
    pub format: u32,
    pub header: EvalHeader,
    pub complete: bool,
    /// `--limit` or `--only` was given.
    pub partial: bool,
    pub directions: Vec<DirectionSummary>,
    pub words: Vec<WordSummary>,
    pub explanations_supported: bool,
}

pub const SUMMARY_FORMAT: u32 = 1;

/// The summary of a run.
pub fn summary(r: &EvalReport) -> EvalSummary {
    let directions = DIRECTIONS
        .iter()
        .filter_map(|(from, to)| {
            let d = format!("{from}>{to}");
            let items: Vec<_> = r
                .items
                .iter()
                .filter(|i| i.kind == EvalKind::Translate && i.direction == d)
                .collect();
            (!items.is_empty()).then(|| DirectionSummary {
                in_target: items
                    .iter()
                    .filter(|i| i.in_target_lang == Some(true))
                    .count(),
                items: items.len(),
                median_ttft_ms: median(items.iter().map(|i| i.ttft_ms as f64).collect())
                    .map(|m| m.round() as u64),
                median_tokens_per_s: median(items.iter().filter_map(|i| i.tokens_per_s).collect())
                    .map(|m| (m * 10.0).round() / 10.0),
                direction: d,
            })
        })
        .collect();
    let words = [Lang::Zh, Lang::En, Lang::Ru]
        .into_iter()
        .filter_map(|l| {
            let items: Vec<_> = r
                .items
                .iter()
                .filter(|i| i.kind == EvalKind::Explain && i.direction == l.as_str())
                .collect();
            let checked: Vec<bool> = items.iter().filter_map(|i| i.matches_dictionary).collect();
            (!items.is_empty()).then(|| WordSummary {
                lang: l,
                items: items.len(),
                structured: items.iter().filter(|i| i.structured == Some(true)).count(),
                matches: checked.iter().filter(|m| **m).count(),
                checked: checked.len(),
                median_total_ms: median(items.iter().map(|i| i.total_ms as f64).collect())
                    .map(|m| m.round() as u64),
            })
        })
        .collect();
    EvalSummary {
        format: SUMMARY_FORMAT,
        header: r.header.clone(),
        complete: !r.incomplete,
        partial: r.header.limit.is_some() || r.header.only.is_some(),
        directions,
        words,
        explanations_supported: r.header.kind.is_general(),
    }
}

fn arrow(direction: &str) -> String {
    direction.replace('>', " → ")
}

/// The summary tables (also printed by the CLI).
pub fn render_summary(r: &EvalReport) -> String {
    let s = summary(r);
    let mut out = String::new();
    if !s.directions.is_empty() {
        out.push_str(
            "| Direction | Items | In target language | Median TTFT (ms) | Median tokens/s |\n",
        );
        out.push_str("|---|---|---|---|---|\n");
        for d in &s.directions {
            out.push_str(&format!(
                "| {} | {} | {} | {} | {} |\n",
                arrow(&d.direction),
                d.items,
                rate(d.in_target, d.items),
                opt(d.median_ttft_ms.map(|m| m as f64), 0),
                opt(d.median_tokens_per_s, 1),
            ));
        }
    }
    if !s.words.is_empty() {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str("| Words | Items | Structured | Matches dictionary | Median total (s) |\n");
        out.push_str("|---|---|---|---|---|\n");
        for w in &s.words {
            out.push_str(&format!(
                "| {} | {} | {} | {} | {} |\n",
                w.lang,
                w.items,
                rate(w.structured, w.items),
                rate(w.matches, w.checked),
                opt(w.median_total_ms.map(|m| m as f64 / 1000.0), 1),
            ));
        }
    }
    if !s.explanations_supported {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str("Words: not supported by this model (translation-only).\n");
    }
    out
}

/// Models side by side (specs/007 data-model.md §5 EvalComparison).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EvalComparison {
    pub set_version: u32,
    pub models: Vec<EvalSummary>,
    pub rows: Vec<ComparisonRow>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ComparisonRow {
    /// `direction` or `words`
    pub kind: &'static str,
    /// `zh>en` or a word language.
    pub key: String,
    /// One cell per model, in the order of `models`.
    pub cells: Vec<String>,
}

/// Builds the comparison; summaries of different eval set versions are refused.
pub fn compare(models: Vec<EvalSummary>) -> Result<EvalComparison, String> {
    let mut versions: Vec<u32> = models.iter().map(|m| m.header.eval_set).collect();
    versions.sort_unstable();
    versions.dedup();
    if versions.len() > 1 {
        let list: Vec<String> = versions.iter().map(|v| format!("v{v}")).collect();
        return Err(format!(
            "reports use different eval sets: {}",
            list.join(", ")
        ));
    }
    let mut rows = Vec::new();
    for (from, to) in DIRECTIONS {
        let key = format!("{from}>{to}");
        let cells: Vec<Option<String>> = models
            .iter()
            .map(|m| {
                m.directions.iter().find(|d| d.direction == key).map(|d| {
                    format!(
                        "{}/{} · {} s · {} t/s",
                        d.in_target,
                        d.items,
                        opt(d.median_ttft_ms.map(|ms| ms as f64 / 1000.0), 1),
                        opt(d.median_tokens_per_s, 1)
                    )
                })
            })
            .collect();
        if cells.iter().any(Option::is_some) {
            rows.push(ComparisonRow {
                kind: "direction",
                key,
                cells: cells
                    .into_iter()
                    .map(|c| c.unwrap_or_else(|| "–".into()))
                    .collect(),
            });
        }
    }
    for l in [Lang::Zh, Lang::En, Lang::Ru] {
        if !models.iter().any(|m| m.words.iter().any(|w| w.lang == l)) {
            continue;
        }
        let cells = models
            .iter()
            .map(|m| match m.words.iter().find(|w| w.lang == l) {
                Some(w) => format!(
                    "{}/{} structured · {} s",
                    w.structured,
                    w.items,
                    opt(w.median_total_ms.map(|ms| ms as f64 / 1000.0), 1)
                ),
                None if !m.explanations_supported => "not supported".into(),
                None => "–".into(),
            })
            .collect();
        rows.push(ComparisonRow {
            kind: "words",
            key: l.to_string(),
            cells,
        });
    }
    Ok(EvalComparison {
        set_version: versions.first().copied().unwrap_or(EVAL_SET_VERSION),
        models,
        rows,
    })
}

/// The comparison table (printed by `eval compare`).
pub fn render_comparison_table(c: &EvalComparison) -> String {
    let mut out = String::from("| Direction |");
    for m in &c.models {
        out.push_str(&format!(" {} |", cell(&m.header.model_id)));
    }
    out.push_str("\n|---|");
    out.push_str(&"---|".repeat(c.models.len()));
    out.push('\n');
    for r in &c.rows {
        let label = match r.kind {
            "direction" => arrow(&r.key),
            _ => format!("Words {}", r.key),
        };
        out.push_str(&format!("| {label} |"));
        for x in &r.cells {
            out.push_str(&format!(" {} |", cell(x)));
        }
        out.push('\n');
    }
    out
}

/// The `<timestamp>-compare.md` file: the runs, then the table.
pub fn render_comparison_markdown(c: &EvalComparison) -> String {
    let mut out = format!(
        "# OfflineGloss model comparison\n\nEval set v{}. Cells: in target language · median \
         time to first token · median tokens per second; words: structured answers · median \
         total time.\n\n| Model | Kind | Version | Device class | Threads | Date | Run |\n\
         |---|---|---|---|---|---|---|\n",
        c.set_version
    );
    for m in &c.models {
        let h = &m.header;
        let mut run = if m.complete { "complete" } else { "incomplete" }.to_owned();
        if m.partial {
            run.push_str(", partial");
        }
        out.push_str(&format!(
            "| {} — {} | {} | {} | {} | {} | {} | {} |\n",
            cell(&h.model_id),
            cell(&h.model_name),
            h.kind.as_str(),
            cell(&h.model_version),
            h.device_class.as_str(),
            h.threads,
            cell(&h.date),
            run
        ));
    }
    out.push('\n');
    out.push_str(&render_comparison_table(c));
    out
}

/// The full Markdown report.
pub fn render_markdown(r: &EvalReport) -> String {
    let h = &r.header;
    let mut out = String::from("# OfflineGloss evaluation report\n\n| | |\n|---|---|\n");
    let mut row = |k: &str, v: String| out.push_str(&format!("| {k} | {} |\n", cell(&v)));
    row("Model", format!("{} — {}", h.model_id, h.model_name));
    row(
        "Kind",
        match h.kind {
            ModelKind::General => "general",
            ModelKind::Translation => "translation-only",
        }
        .to_owned(),
    );
    row("Model version", h.model_version.clone());
    row(
        "File sha256",
        h.model_sha256.clone().unwrap_or_else(|| "unknown".into()),
    );
    row("Eval set", format!("v{}", h.eval_set));
    row("Prompt version", h.prompt_version.to_string());
    row("Threads", h.threads.to_string());
    row("Context", h.context.to_string());
    row("Device class", h.device_class.as_str().to_owned());
    row("Date", h.date.clone());
    let mut run = String::new();
    if r.incomplete {
        run.push_str(&format!(
            "**incomplete**: stopped after {} of {} items",
            r.items.len(),
            r.planned
        ));
    } else {
        run.push_str("complete");
    }
    if let Some(n) = h.limit {
        run.push_str(&format!(
            "; partial: first {n} per direction and language (--limit)"
        ));
    }
    if let Some(k) = h.only {
        run.push_str(&format!(
            "; only {}",
            match k {
                EvalKind::Translate => "translations",
                EvalKind::Explain => "words",
                EvalKind::Write => "writing",
                EvalKind::Phrase => "phrases",
            }
        ));
    }
    row("Run", run);

    out.push_str("\n## Summary\n\n");
    out.push_str(&render_summary(r));

    let tr: Vec<&ItemResult> = r
        .items
        .iter()
        .filter(|i| i.kind == EvalKind::Translate)
        .collect();
    if !tr.is_empty() {
        out.push_str("\n## Translations\n");
        for (from, to) in DIRECTIONS {
            let d = format!("{from}>{to}");
            let items: Vec<_> = tr.iter().filter(|i| i.direction == d).collect();
            if items.is_empty() {
                continue;
            }
            out.push_str(&format!(
                "\n### {from} → {to}\n\n| # | ID | Input | Output | TTFT ms | Total ms | Tok/s | Target lang | Rating |\n|---|---|---|---|---|---|---|---|---|\n"
            ));
            for (n, i) in items.iter().enumerate() {
                let output = match &i.error {
                    Some(e) => format!("**error:** {e}"),
                    None => i.output.clone(),
                };
                out.push_str(&format!(
                    "| {} | {} | {} | {} | {} | {} | {} | {} | |\n",
                    n + 1,
                    i.id,
                    cell(&i.input),
                    cell(&output),
                    i.ttft_ms,
                    i.total_ms,
                    opt(i.tokens_per_s, 1),
                    flag(i.in_target_lang),
                ));
            }
        }
    }
    let words: Vec<&ItemResult> = r
        .items
        .iter()
        .filter(|i| i.kind == EvalKind::Explain)
        .collect();
    if !words.is_empty() {
        out.push_str(
            "\n## Words\n\n| # | ID | Word | Context | Explanation | TTFT ms | Total ms | Tok/s | Structured | Matches dictionary | Rating |\n|---|---|---|---|---|---|---|---|---|---|---|\n",
        );
        for (n, i) in words.iter().enumerate() {
            let output = match &i.error {
                Some(e) => format!("**error:** {e}"),
                None => i.output.clone(),
            };
            out.push_str(&format!(
                "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | |\n",
                n + 1,
                i.id,
                cell(&i.input),
                cell(i.context.as_deref().unwrap_or("")),
                cell(&output),
                i.ttft_ms,
                i.total_ms,
                opt(i.tokens_per_s, 1),
                flag(i.structured),
                flag(i.matches_dictionary),
            ));
        }
    }
    out
}

/// File stem `<timestamp>-<model>` for the report files.
pub fn report_stem(model_id: &str, now: time::OffsetDateTime) -> String {
    let ts = now
        .format(time::macros::format_description!(
            "[year][month][day]T[hour][minute][second]Z"
        ))
        .expect("valid format");
    format!("{ts}-{model_id}")
}

/// [`report_stem`] for the current time.
pub fn report_stem_now(model_id: &str) -> String {
    report_stem(model_id, time::OffsetDateTime::now_utc())
}

/// Header for a run of `engine` (the caller fills in what it knows about the model file).
pub fn header(
    info: &ModelInfo,
    model_name: &str,
    model_version: &str,
    model_sha256: Option<String>,
    limit: Option<usize>,
    only: Option<EvalKind>,
) -> EvalHeader {
    EvalHeader {
        model_id: info.id.clone(),
        model_name: model_name.to_owned(),
        kind: match info.prompt_format {
            PromptFormat::LangTag => ModelKind::Translation,
            PromptFormat::Chat => ModelKind::General,
        },
        model_version: model_version.to_owned(),
        model_sha256,
        eval_set: EVAL_SET_VERSION,
        prompt_version: prompt::PROMPT_VERSION,
        threads: info.threads,
        context: info.n_ctx,
        device_class: DeviceClass::current(),
        date: crate::userdata::db::now_rfc3339(),
        limit,
        only,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn medians() {
        assert_eq!(median(vec![]), None);
        assert_eq!(median(vec![3.0, 1.0, 2.0]), Some(2.0));
        assert_eq!(median(vec![4.0, 1.0, 2.0, 3.0]), Some(2.5));
    }

    #[test]
    fn cells_escape_pipes_and_newlines() {
        assert_eq!(cell("a|b\n\nc"), "a\\|b<br><br>c");
    }

    #[test]
    fn gloss_matching() {
        use super::super::explain::StructuredExplanation;
        let body = |senses: &[&str]| {
            ExplanationBody::Structured(StructuredExplanation {
                lemma: "x".into(),
                pos: "n".into(),
                pronunciation: None,
                meaning_in_context: None,
                senses: senses.iter().map(|s| (*s).to_owned()).collect(),
                examples: vec![],
                notes: None,
            })
        };
        assert!(matches_gloss("book", &body(&["a Book", "volume"])));
        assert!(matches_gloss("to plan, to intend", &body(&["intend"])));
        assert!(matches_gloss("hello; hi (greeting)", &body(&["Hello!"])));
        assert!(!matches_gloss("ledger", &body(&["book"])));
        assert!(!matches_gloss(
            "book",
            &ExplanationBody::Unstructured {
                text: "book".into()
            }
        ));
    }
}
