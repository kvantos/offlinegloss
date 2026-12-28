//! The model part of the writing check (research R4): several small requests, each checked
//! in core. The model only copies words of the text; what it copied is looked up, and a
//! quote that is not there never becomes a finding (FR-020). Reasons come from core.

use std::time::Instant;

use serde_json::Value;

use super::en::{self, LanguageRules};
use super::intent::{Audience, Intent};
use super::parts::{self, SectionInfo};
use super::profile::Profile;
use super::prompt::{self, MAIN_MESSAGE};
use super::rules::Raw;
use super::text::{BlockKind, CharMap, Document, Section, Sentence, Shape, Span, fold};
use super::{
    Category, CheckRequest, Finding, MainMessage, NotRead, NotRun, Origin, Priority, SectionRead,
    Skipped, Tone, Whereabouts, WriteSettings,
};
use crate::cancel::CancelFlag;
use crate::llm::{GenEnd, GenRequest, LlmEngine, LlmError, PromptFormat, strip_think};
use crate::structure::paragraphs;
use crate::{CoreError, Result};

/// Up to this many characters the model part reads the text in one request each, as in 008
/// (specs/010-long-texts research R2).
pub const SINGLE_REQUEST_CHARS: usize = 10_000;
/// Longest text of the model part, whole or chosen sections together (010 FR-001).
pub const MAX_LONG_CHARS: usize = 30_000;
/// The main message is early when it is in one of the first sentences (FR-016).
const EARLY_SENTENCES: usize = 3;
/// A goal or next steps in a report need this many words of the text: one word ("inform")
/// is somewhere in every long text (010 research F1).
const PART_WORDS: usize = 3;
/// A quote whose first words are in the text one after another, at least this many, is from
/// the text, also when the model joined it with a later sentence (011 E1).
const BEGINNING_WORDS: usize = 8;
/// The retry is not greedy: the same question would give the same unreadable answer.
const RETRY_TEMPERATURE: f32 = 0.3;

/// Characters the model part reads: the whole text, or the chosen sections or paragraphs
/// together. Unknown ones are refused.
pub fn read_chars(req: &CheckRequest) -> Result<usize> {
    let text = req.text.as_str();
    req.validate_choice()?;
    if !req.paragraphs.is_empty() {
        let places = Whereabouts::of(text, req.shape(false).format);
        let chosen = paragraphs::choose(&places.paragraphs, &req.paragraphs)?;
        return Ok(chosen
            .iter()
            .map(|p| super::parts::chars(text, &p.span))
            .sum());
    }
    if req.sections.is_empty() {
        return Ok(text.chars().count());
    }
    let doc = Document::parse(text, req.shape(req.profile == Some(Profile::Email)));
    let all = super::parts::sections(&doc);
    let chosen = super::parts::choose(&all, text, &req.sections)?;
    Ok(all
        .iter()
        .filter(|s| chosen.contains(&s.number))
        .map(|s| super::parts::chars(text, &s.span))
        .sum())
}

/// The limit of the model part for `req` (specs/010-long-texts FR-001, FR-017).
pub fn validate_request(req: &CheckRequest) -> Result<()> {
    validate_chars(read_chars(req)?)
}

/// Refuses texts that are too long for the model part.
pub fn validate_length(text: &str) -> Result<()> {
    validate_chars(text.chars().count())
}

/// [`validate_length`] for a count, e.g. of chosen sections.
pub fn validate_chars(chars: usize) -> Result<()> {
    if chars > MAX_LONG_CHARS {
        return Err(CoreError::InvalidInput(format!(
            "the text has {chars} characters; the AI check reads at most {MAX_LONG_CHARS}. \
             Choose sections or paragraphs to check a longer text"
        )));
    }
    Ok(())
}

// ------------------------------------------------------------------ quotes

/// Lowercase runs of letters and digits with their places; everything else is ignored when
/// words are compared, so quotes may differ in punctuation, spacing and capitals.
pub(crate) fn tokens(s: &str) -> Vec<(String, Span)> {
    let mut out: Vec<(String, Span)> = Vec::new();
    for (i, c) in s.char_indices() {
        if !c.is_alphanumeric() {
            continue;
        }
        let end = i + c.len_utf8();
        match out.last_mut() {
            Some((w, span)) if span.end == i => {
                w.extend(c.to_lowercase());
                span.end = end;
            }
            _ => out.push((c.to_lowercase().collect(), i..end)),
        }
    }
    out
}

pub(crate) fn same_words(a: &str, b: &str) -> bool {
    let (a, b) = (tokens(a), tokens(b));
    a.iter().map(|t| &t.0).eq(b.iter().map(|t| &t.0))
}

/// Finds quotes in one text.
pub struct Quotes<'a> {
    text: &'a str,
    tokens: Vec<(String, Span)>,
}

impl<'a> Quotes<'a> {
    pub fn new(text: &'a str) -> Self {
        Self {
            text,
            tokens: tokens(text),
        }
    }

    /// Every place with the words of `quote`, with the end mark that follows them.
    pub fn find(&self, quote: &str) -> Vec<Span> {
        let want = tokens(quote);
        if want.is_empty() {
            return Vec::new();
        }
        self.tokens
            .windows(want.len())
            .filter(|w| w.iter().zip(&want).all(|(a, b)| a.0 == b.0))
            .map(|w| {
                let (start, end) = (w[0].1.start, w[w.len() - 1].1.end);
                let mark = self.text[end..].starts_with(['.', '?', '!']);
                start..end + usize::from(mark)
            })
            .collect()
    }
}

impl Quotes<'_> {
    /// The longest beginning of `quote` that is in the text, of [`BEGINNING_WORDS`] or more.
    fn find_beginning(&self, quote: &str) -> Option<Span> {
        let want = tokens(quote);
        let same = |i: usize| {
            let both = self.tokens[i..].iter().zip(&want);
            both.take_while(|(a, b)| a.0 == b.0).count()
        };
        let (n, i) = (0..self.tokens.len())
            .map(|i| (same(i), std::cmp::Reverse(i)))
            .max()?;
        let i = i.0;
        (n >= BEGINNING_WORDS).then(|| self.tokens[i].1.start..self.tokens[i + n - 1].1.end)
    }
}

/// `"none"` and `"[not specified]"` mean the same as an empty answer.
fn is_placeholder(quote: &str) -> bool {
    let q = quote.trim();
    q.starts_with('[') && q.ends_with(']')
        || ["none", "n/a", "not specified", "not mentioned", "empty"]
            .iter()
            .any(|p| same_words(q, p))
}

/// A whole word or phrase of `list` in `s`.
pub(super) fn has_phrase(s: &str, list: &[String]) -> bool {
    let q = Quotes::new(s);
    list.iter().any(|p| !q.find(p).is_empty())
}

pub(super) fn has_digit(s: &str) -> bool {
    s.chars().any(|c| c.is_ascii_digit())
}

/// A date or time one can act on.
fn has_time(s: &str, lang: &LanguageRules) -> bool {
    has_digit(s) || has_phrase(s, &lang.time_words)
}

/// A sentence that asks the reader for something.
fn asks(s: &str, lang: &LanguageRules) -> bool {
    s.contains('?')
        || has_phrase(s, &lang.asks)
        // "Send me the form", also after "In order to start, …".
        || s.split([',', ';', ':']).any(|part| {
            tokens(part)
                .first()
                .is_some_and(|(w, _)| lang.ask_verbs.contains(w))
        })
}

// ------------------------------------------------------------------ parts

/// The text of one check, prepared for looking up answers.
pub struct Checked<'a> {
    pub(super) doc: Document<'a>,
    pub(super) quotes: Quotes<'a>,
    lang: &'static LanguageRules,
}

/// What the parts request said, checked against the text.
#[derive(Debug, Clone, PartialEq)]
pub struct PartsAnswer {
    /// Names of the parts that are not in the text.
    pub missing: Vec<&'static str>,
    /// Place of the main message, and whether it is early; `None` when it is not in the
    /// text's own sentences.
    pub main_message: Option<(Span, bool)>,
}

/// What the tone request said, checked against the text.
#[derive(Debug, Clone, PartialEq)]
pub struct ToneAnswer {
    /// A name of [`prompt::TONES`]; a mismatch without words from the text is `fits`.
    pub tone: &'static str,
    pub place: Option<Span>,
    /// The model's reason, when it belongs to this tone.
    pub reason: Option<String>,
}

/// Two sections of a report that say the same, in the order of the text.
#[derive(Debug, Clone, PartialEq)]
pub struct OverlapAnswer {
    pub headings: [String; 2],
    /// The sentences that show it, one in each section.
    pub places: [Span; 2],
}

/// A corrected sentence.
#[derive(Debug, Clone, PartialEq)]
pub struct Correction {
    /// Index into the sentences of the request.
    pub index: usize,
    pub corrected: String,
}

/// The JSON value in `raw`; text around it (code fences) is ignored.
pub(crate) fn json_value(raw: &str, open: char, close: char) -> Option<Value> {
    let raw = strip_think(raw);
    let (start, end) = (raw.find(open)?, raw.rfind(close)?);
    serde_json::from_str(raw.get(start..=end)?).ok()
}

pub fn parse_intent(raw: &str) -> Option<Intent> {
    strip_think(raw)
        .trim()
        .trim_matches(['"', '.', '`'])
        .parse()
        .ok()
}

/// The answer of [`prompt::rude`].
pub(super) fn parse_rude(raw: &str) -> Option<bool> {
    match strip_think(raw).trim().trim_matches(['"', '.', '`']) {
        s if s.eq_ignore_ascii_case("yes") => Some(true),
        s if s.eq_ignore_ascii_case("no") => Some(false),
        _ => None,
    }
}

impl<'a> Checked<'a> {
    pub fn new(text: &'a str, shape: impl Into<Shape>) -> Self {
        Self {
            doc: Document::parse(text, shape),
            quotes: Quotes::new(text),
            lang: en::rules(),
        }
    }

    /// The whole sentence around `place`, at least `place` itself.
    pub(super) fn sentence_around(&self, place: &Span) -> &'a str {
        let s = self
            .doc
            .sentences()
            .map(|(_, s)| &s.span)
            .find(|s| s.contains(&place.start));
        match s {
            Some(s) => &self.doc.text[s.start..s.end.max(place.end)],
            None => &self.doc.text[place.clone()],
        }
    }

    /// Whether `place` is only the name under the text. A signature with a phone number or
    /// an address is a way to reach the writer.
    fn only_signature(&self, place: &Span) -> bool {
        self.doc.blocks.iter().any(|b| {
            let s = &self.doc.text[b.span.clone()];
            b.kind == BlockKind::Signature
                && b.span.contains(&place.start)
                && !s.contains('@')
                && !has_digit(s)
        })
    }

    /// Places of a part. Models sometimes join sentences that are apart in the text; the
    /// first one then counts.
    pub(super) fn find_part(&self, quote: &str) -> Vec<Span> {
        let places = self.quotes.find(quote);
        if !places.is_empty() {
            return places;
        }
        // The number above a paragraph is not in the text (specs/011-text-structure R8).
        if let Some(q) = parts::without_label(quote) {
            return self.find_part(q);
        }
        match quote.split_once(". ") {
            Some((first, _)) if tokens(first).len() > 3 => self.quotes.find(first),
            _ => places,
        }
    }

    /// The further checks of R4: words from the text that cannot be the part.
    fn has_part(&self, intent: Intent, part: &str, quote: &str) -> bool {
        if is_placeholder(quote) {
            return false;
        }
        let mut places = self.find_part(quote);
        if places.is_empty() {
            places.extend(self.quotes.find_beginning(quote));
        }
        let Some(first) = places.first() else {
            return false;
        };
        // Judge what is in the text, not what the model wrote around it.
        let quote = &self.doc.text[first.clone()];
        let in_sentence =
            |f: &dyn Fn(&str) -> bool| places.iter().any(|p| f(self.sentence_around(p)));
        match (intent, part) {
            (_, "by_when" | "when" | "return_date") => has_time(quote, self.lang),
            (_, "evidence") => has_digit(quote),
            (Intent::Report, "goal" | "next_steps") => tokens(quote).len() >= PART_WORDS,
            (Intent::Request, "what") => in_sentence(&|s| asks(s, self.lang)),
            (Intent::Email, "action") => {
                in_sentence(&|s| asks(s, self.lang) || has_phrase(s, &self.lang.no_action))
            }
            (_, "contact") => places.iter().any(|p| !self.only_signature(p)),
            _ => true,
        }
    }

    /// `None`: the answer cannot be read.
    pub fn parts(&self, intent: Intent, raw: &str) -> Option<PartsAnswer> {
        let v = json_value(raw, '{', '}')?;
        let field = |k: &str| v.get(k).and_then(Value::as_str);
        let mut missing = Vec::new();
        for part in intent.parts() {
            if !self.has_part(intent, part, field(part)?) {
                missing.push(*part);
            }
        }
        Some(PartsAnswer {
            missing,
            main_message: self.main_message(field(MAIN_MESSAGE)?),
        })
    }

    fn main_message(&self, quote: &str) -> Option<(Span, bool)> {
        let places = self.find_part(quote);
        // Very short sentences ("Thanks a lot!") do not push the message back.
        let body: Vec<&Sentence> = self
            .doc
            .sentences()
            .filter(|(b, _)| matches!(b.kind, BlockKind::Paragraph | BlockKind::ListItem))
            .map(|(_, s)| s)
            .filter(|s| s.len() > 3)
            .collect();
        places.into_iter().find_map(|p| {
            let i = body.iter().position(|s| s.span.contains(&p.start))?;
            Some((p, i < EARLY_SENTENCES))
        })
    }

    /// Sections that could repeat each other; a summary repeats the others on purpose.
    fn own_sections(&self) -> Vec<Section> {
        let mut sections = self.doc.sections();
        sections.retain(|s| {
            let heading = &self.doc.text[s.heading.clone()];
            !self
                .lang
                .summary_headings
                .iter()
                .any(|h| same_words(h, heading))
        });
        sections
    }

    /// Whether there is anything to compare.
    pub fn has_sections(&self) -> bool {
        self.own_sections().len() > 1
    }

    /// The outer `None`: the answer cannot be read; the inner one: no overlap.
    pub fn overlap(&self, raw: &str) -> Option<Option<OverlapAnswer>> {
        let v = json_value(raw, '{', '}')?;
        let field = |k: &str| v.get(k).and_then(Value::as_str);
        let (first, second) = (field("first")?, field("second")?);
        if !field("same")?.eq_ignore_ascii_case("yes") {
            return Some(None);
        }
        let sections = self.own_sections();
        let places = |quote: &str| -> Vec<(usize, Span)> {
            self.find_part(quote)
                .into_iter()
                .filter_map(|p| {
                    let i = sections.iter().position(|s| s.body.contains(&p.start))?;
                    Some((i, p))
                })
                .collect()
        };
        let (a, b) = (places(first), places(second));
        let pair = a
            .iter()
            .flat_map(|x| b.iter().map(move |y| (x, y)))
            .find(|(x, y)| x.0 != y.0);
        let Some((x, y)) = pair else {
            return Some(None);
        };
        let (x, y) = if x.0 < y.0 { (x, y) } else { (y, x) };
        let of = |s: &Span| &self.doc.text[s.clone()];
        if other_figures(of(&x.1), of(&y.1)) {
            return Some(None);
        }
        Some(Some(OverlapAnswer {
            headings: [x, y].map(|p| of(&sections[p.0].heading).to_owned()),
            places: [x.1.clone(), y.1.clone()],
        }))
    }

    /// The overlap answer for two sections asked alone (specs/010-long-texts research R4): one
    /// quote in each. Quotes that cannot be placed still count when the pair is `sure`
    /// ([`super::parts::Pair::sure`]); the places are then their beginnings.
    /// The outer `None`: the answer cannot be read; the inner one: no overlap.
    pub fn pair(
        &self,
        raw: &str,
        first: &SectionInfo,
        second: &SectionInfo,
        sure: bool,
    ) -> Option<Option<OverlapAnswer>> {
        let v = json_value(raw, '{', '}')?;
        let field = |k: &str| v.get(k).and_then(Value::as_str);
        let (a, b) = (field("first")?, field("second")?);
        if !field("same")?.eq_ignore_ascii_case("yes") {
            return Some(None);
        }
        let place = |quote: &str, s: &SectionInfo| {
            self.find_part(quote)
                .into_iter()
                .find(|p| s.span.contains(&p.start))
        };
        let places = match (place(a, first), place(b, second)) {
            (Some(x), Some(y)) => Some([x, y]),
            _ => match (place(b, first), place(a, second)) {
                (Some(x), Some(y)) => Some([x, y]),
                _ => None,
            },
        };
        let of = |s: &Span| &self.doc.text[s.clone()];
        // A rewritten quote is not in the text at all; one found elsewhere (the same
        // sentence twice, another section) is no pair.
        let rewritten = || {
            let found = [a, b].map(|q| self.find_part(q));
            found.iter().any(Vec::is_empty)
                && found
                    .iter()
                    .flatten()
                    .all(|p| first.span.contains(&p.start) || second.span.contains(&p.start))
        };
        let places = match places {
            Some([x, y]) if other_figures(of(&x), of(&y)) => return Some(None),
            Some(p) => p,
            None if sure && rewritten() => match (self.beginning(first), self.beginning(second)) {
                (Some(x), Some(y)) => [x, y],
                _ => return Some(None),
            },
            None => return Some(None),
        };
        Some(Some(OverlapAnswer {
            headings: [first.heading.clone(), second.heading.clone()],
            places,
        }))
    }

    /// Where a section begins for the reader: its heading, or its first sentence when it has
    /// none of its own.
    fn beginning(&self, s: &SectionInfo) -> Option<Span> {
        if !s.numbered {
            return Some(s.heading_span.clone()).filter(|h| !h.is_empty());
        }
        self.doc
            .sentences()
            .map(|(_, x)| &x.span)
            .find(|x| s.span.contains(&x.start))
            .cloned()
    }

    /// `None`: the answer cannot be read.
    pub fn tone(&self, raw: &str) -> Option<ToneAnswer> {
        let v = json_value(raw, '{', '}')?;
        let field = |k: &str| v.get(k).and_then(Value::as_str);
        let said = field("tone")?;
        let tone = *prompt::TONES.iter().find(|t| same_words(t, said))?;
        let place = self.quotes.find(field("words")?).into_iter().next();
        // Small models call almost every text "demanding" but then quote nothing (S1).
        let verdict = match &place {
            Some(_) => tone,
            None => prompt::TONES[0],
        };
        let reason = field("reason")
            .map(str::trim)
            .filter(|r| verdict == tone && r.ends_with('.') && r.split(' ').count() > 1)
            .map(str::to_owned);
        Some(ToneAnswer {
            tone: verdict,
            place: place.filter(|_| verdict != prompt::TONES[0]),
            reason,
        })
    }

    /// The answer of [`prompt::harsh`]: the tone it says, with the place of the words also
    /// when it fits, since [`prompt::rude`] decides. `None`: the answer cannot be read.
    pub(super) fn harsh_in(&self, raw: &str, within: impl Fn(&Span) -> bool) -> Option<ToneAnswer> {
        let v = json_value(raw, '{', '}')?;
        let field = |k: &str| v.get(k).and_then(Value::as_str);
        let said = field("tone")?;
        let tone = *prompt::HARSH_TONES.iter().find(|t| same_words(t, said))?;
        // A sentence longer than the answer may be is cut, often inside its last word.
        let words = field("words")?;
        let cut = words.rsplit_once(' ').map_or("", |(w, _)| w);
        let place = [words, cut]
            .iter()
            .find_map(|q| self.find_part(q).into_iter().find(&within));
        let reason = field("reason")
            .map(str::trim)
            .filter(|r| r.ends_with('.') && r.split(' ').count() > 1)
            // The user does not know the numbers the model saw.
            .filter(|r| !names_label(r))
            .map(str::to_owned);
        Some(ToneAnswer {
            tone,
            place,
            reason,
        })
    }

    /// Sentences for the grammar requests: the writer's own, not too short or too long.
    pub fn grammar_sentences(&self) -> Vec<Span> {
        self.doc
            .sentences()
            .filter(|(b, _)| matches!(b.kind, BlockKind::Paragraph | BlockKind::ListItem))
            .filter(|(_, s)| {
                let chars = self.doc.text[s.span.clone()].chars().count();
                s.len() >= 3 && chars <= prompt::SENTENCE_CHARS
            })
            .map(|(_, s)| s.span.clone())
            .collect()
    }

    /// Short forms, when the reader and the rest of the text are formal (FR-019).
    pub(super) fn contractions(&self, tone: Option<&str>) -> Vec<Span> {
        let formal = |kind: BlockKind, list: &[String]| {
            self.doc
                .blocks
                .iter()
                .any(|b| b.kind == kind && has_phrase(&self.doc.text[b.span.clone()], list))
        };
        let formal = formal(BlockKind::Greeting, &self.lang.formal_greetings)
            || formal(BlockKind::Closing, &self.lang.formal_closings);
        if !formal || tone == Some("too casual") || self.doc.text.contains('!') {
            return Vec::new();
        }
        self.doc
            .sentences()
            .flat_map(|(_, s)| &s.words)
            .filter(|w| {
                self.lang.contractions.contains(&w.lower)
                    || self
                        .lang
                        .contraction_endings
                        .iter()
                        .any(|e| w.lower.ends_with(e.as_str()))
            })
            .map(|w| w.span.clone())
            .collect()
    }
}

// ------------------------------------------------------------------ grammar

/// Corrections for `sentences` that change a word and keep the sentence (R4). `None`: the
/// answer cannot be read.
pub fn corrections(sentences: &[&str], raw: &str) -> Option<Vec<Correction>> {
    let v = json_value(raw, '[', ']')?;
    let mut out: Vec<Correction> = Vec::new();
    for item in v.as_array()? {
        let n = item.get("n").and_then(Value::as_u64)? as usize;
        let corrected = item.get("corrected").and_then(Value::as_str)?.trim();
        let Some(original) = n.checked_sub(1).and_then(|i| sentences.get(i)) else {
            continue;
        };
        if is_correction(en::rules(), original, corrected) && !out.iter().any(|c| c.index == n - 1)
        {
            out.push(Correction {
                index: n - 1,
                corrected: corrected.to_owned(),
            });
        }
    }
    Some(out)
}

fn is_correction(lang: &LanguageRules, original: &str, corrected: &str) -> bool {
    let (a, b) = (tokens(original), tokens(corrected));
    // "2 March" and "March 2" are both right.
    let without_dates = |t: &[(String, Span)]| -> Vec<String> {
        t.iter()
            .map(|(w, _)| w.clone())
            .filter(|w| !has_digit(w) && !lang.months.contains(w))
            .collect()
    };
    if without_dates(&a) == without_dates(&b) {
        return false;
    }
    let changed = word_changes(&a, &b);
    let figures = |t: &[(String, Span)]| -> Vec<String> {
        t.iter()
            .filter(|(w, _)| has_digit(w))
            .map(|(w, _)| w.clone())
            .collect()
    };
    changed > 0 && changed * 3 <= a.len().max(b.len()) && figures(&a) == figures(&b)
}

/// Both have figures, but none in common: they tell different facts.
pub(super) fn other_figures(a: &str, b: &str) -> bool {
    let figures = |s: &str| -> Vec<String> {
        s.split_whitespace()
            .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()))
            .filter(|w| has_digit(w))
            .map(|w| w.replace(',', ""))
            .collect()
    };
    let (a, b) = (figures(a), figures(b));
    !a.is_empty() && !b.is_empty() && !a.iter().any(|f| b.contains(f))
}

/// Words added, removed or replaced.
fn word_changes(a: &[(String, Span)], b: &[(String, Span)]) -> usize {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let replace = diagonal + usize::from(x.0 != y.0);
            diagonal = row[j + 1];
            row[j + 1] = replace.min(diagonal + 1).min(row[j] + 1);
        }
    }
    row[b.len()]
}

/// Names what a correction changes: the words between the common beginning and end.
fn grammar_reason(lang: &LanguageRules, original: &str, corrected: &str) -> String {
    let (a, b) = (
        original.split_whitespace().collect::<Vec<_>>(),
        corrected.split_whitespace().collect::<Vec<_>>(),
    );
    let head = a
        .iter()
        .zip(&b)
        .take_while(|(x, y)| same_words(x, y))
        .count();
    let tail = a[head..]
        .iter()
        .rev()
        .zip(b[head..].iter().rev())
        .take_while(|(x, y)| same_words(x, y))
        .count();
    let words = |w: &[&str]| {
        w.join(" ")
            .trim_matches(|c: char| !c.is_alphanumeric())
            .to_owned()
    };
    let (from, to) = (&a[head..a.len() - tail], &b[head..b.len() - tail]);
    if from.len().max(to.len()) > 6 {
        return lang.reason("grammar_sentence", &[]);
    }
    if from.is_empty() {
        // With the next word: "a new" says more than "a".
        let to = words(&b[head..(b.len() - tail + 1).min(b.len())]);
        return lang.reason("grammar_missing", &[("to", &to)]);
    }
    if to.is_empty() {
        return lang.reason("grammar_extra", &[("from", &words(from))]);
    }
    lang.reason(
        "grammar_change",
        &[("from", &words(from)), ("to", &words(to))],
    )
}

// ------------------------------------------------------------------ runner

/// A request of the model part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Check {
    Intent,
    Parts,
    Tone,
    /// Sections of a report that say the same.
    Overlap,
    Grammar,
    Wordings,
}

impl Check {
    pub fn as_str(self) -> &'static str {
        match self {
            Check::Intent => "intent",
            Check::Parts => "parts",
            Check::Tone => "tone",
            Check::Overlap => "overlap",
            Check::Grammar => "grammar",
            Check::Wordings => "wordings",
        }
    }
}

/// One generation, for the evaluation.
#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    pub check: Check,
    pub raw: String,
    pub readable: bool,
    pub ms: u64,
}

/// The checked result of the model part, without the rule findings.
#[derive(Debug, Clone, PartialEq)]
pub struct Analysis {
    pub intent: Intent,
    pub intent_proposed: bool,
    pub audience: Audience,
    pub main_message: Option<MainMessage>,
    pub tone: Option<Tone>,
    /// `m1…`, in the order of the requests.
    pub findings: Vec<Finding>,
    pub skipped: Vec<Skipped>,
    pub answers: Vec<Answer>,
    /// Chosen checks that did not run (specs/010-long-texts data-model §4).
    pub not_run: Vec<NotRun>,
    /// Sections a check could not read.
    pub not_read: Vec<NotRead>,
    /// The sections read, when the text was read in parts.
    pub sections: Vec<SectionRead>,
}

/// What one finished request adds, passed on at once (research R5). A request without a
/// readable answer has no step.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Intent {
        intent: Intent,
        proposed: bool,
    },
    Parts {
        main_message: Option<MainMessage>,
        findings: Vec<Finding>,
    },
    Tone {
        tone: Option<Tone>,
        findings: Vec<Finding>,
    },
    /// Only for reports with several sections.
    Overlap {
        findings: Vec<Finding>,
    },
    /// One batch of sentences.
    Grammar {
        findings: Vec<Finding>,
    },
    /// The requests of a text read in parts, before the first of them (010 FR-020).
    Plan {
        requests: usize,
        parts: usize,
        checks: Vec<&'static str>,
        estimate_secs: u32,
    },
    /// After each request of a text read in parts.
    Progress {
        done: usize,
        requests: usize,
        check: &'static str,
        section: Option<usize>,
        /// Where the text is read by paragraph.
        paragraph: Option<usize>,
        remaining_secs: u32,
    },
}

pub(super) struct Runner<'a> {
    pub(super) engine: &'a dyn LlmEngine,
    pub(super) cancel: &'a CancelFlag,
    pub(super) answers: Vec<Answer>,
    pub(super) skipped: Vec<Skipped>,
}

impl Runner<'_> {
    /// [`ask_twice`]; without a readable answer the check is listed as skipped and the others
    /// still count (FR-020).
    pub(super) fn ask<T>(
        &mut self,
        check: Check,
        req: GenRequest,
        parse: impl Fn(&str) -> Option<T>,
    ) -> std::result::Result<Option<T>, LlmError> {
        let (parsed, answers) = ask_twice(self.engine, self.cancel, check, req, parse)?;
        self.answers.extend(answers);
        if parsed.is_none() && !self.skipped.iter().any(|s| s.check == check.as_str()) {
            self.skipped.push(Skipped {
                check: check.as_str().into(),
                reason: en::rules().reason("model_unreadable", &[]),
            });
        }
        Ok(parsed)
    }
}

/// Asks, and asks once more when the answer cannot be read. Returns every answer.
pub(crate) fn ask_twice<T>(
    engine: &dyn LlmEngine,
    cancel: &CancelFlag,
    check: Check,
    mut req: GenRequest,
    parse: impl Fn(&str) -> Option<T>,
) -> std::result::Result<(Option<T>, Vec<Answer>), LlmError> {
    let mut answers = Vec::new();
    for attempt in 0..2 {
        if cancel.is_cancelled() {
            return Err(LlmError::Cancelled);
        }
        if attempt == 1 {
            req.temperature = RETRY_TEMPERATURE;
        }
        let started = Instant::now();
        let out = match engine.generate(&req, cancel, &mut |_| {}) {
            // An answer the context cut is unreadable; asking again would cut it again.
            Err(LlmError::AnswerCut) => {
                answers.push(Answer {
                    check,
                    raw: String::new(),
                    readable: false,
                    ms: started.elapsed().as_millis() as u64,
                });
                return Ok((None, answers));
            }
            r => r?,
        };
        if out.end == GenEnd::Cancelled || cancel.is_cancelled() {
            return Err(LlmError::Cancelled);
        }
        let parsed = parse(&out.text);
        answers.push(Answer {
            check,
            raw: out.text,
            readable: parsed.is_some(),
            ms: started.elapsed().as_millis() as u64,
        });
        if parsed.is_some() {
            return Ok((parsed, answers));
        }
    }
    Ok((None, answers))
}

/// Translation-only models cannot do any of this (FR-022).
pub(super) fn needs_general_model(engine: &dyn LlmEngine) -> std::result::Result<(), LlmError> {
    if engine.model_info().prompt_format == PromptFormat::LangTag {
        return Err(LlmError::ModelNeeded(
            "the writing check needs a general model; a translation-only model cannot do it".into(),
        ));
    }
    Ok(())
}

/// Turns checked answers into findings with ids in the order they come.
pub(super) struct Findings<'a> {
    pub(super) text: &'a str,
    pub(super) map: CharMap,
    pub(super) off: &'a [Category],
    pub(super) count: usize,
    pub(super) places: Whereabouts,
}

impl<'a> Findings<'a> {
    pub(super) fn new(req: &'a CheckRequest, off: &'a [Category]) -> Self {
        let text = req.text.as_str();
        Self {
            text,
            map: CharMap::new(text),
            off,
            count: 0,
            places: Whereabouts::of(text, req.shape(false).format),
        }
    }

    pub(super) fn add(&mut self, raw: Vec<Raw>) -> Vec<Finding> {
        raw.into_iter()
            .filter(|f| !self.off.contains(&f.category))
            .map(|f| {
                self.count += 1;
                let at = f.places.first().map(|p| p.start);
                let id = format!("m{}", self.count);
                let mut f = f.finding(id, Origin::Model, self.text, &self.map);
                if let Some(at) = at {
                    self.places.name(&mut f, at);
                }
                f
            })
            .collect()
    }
}

pub(super) fn raw(
    category: Category,
    rule: &'static str,
    places: Vec<Span>,
    reason: String,
) -> Raw {
    Raw {
        category,
        rule,
        priority: Priority::High,
        places,
        reason,
        suggestions: Vec::new(),
        breaks: Vec::new(),
    }
}

/// What the parts answer means: findings and the main message (FR-016).
pub(super) fn parts_findings(
    intent: Intent,
    indirect: bool,
    a: PartsAnswer,
    text: &str,
    map: &CharMap,
) -> (Vec<Raw>, Option<MainMessage>) {
    let lang = en::rules();
    let mut found = Vec::new();
    for part in a.missing {
        let t = lang.part(intent, part).expect("every part has a text");
        let mut f = raw(Category::MissingPart, part, Vec::new(), t.missing.clone());
        f.suggestions = t.phrases.clone();
        found.push(f);
    }
    let mut main_message = None;
    if let Some((place, early)) = a.main_message {
        // Bad news and apologies may start with the context (FR-016).
        if !early && intent != Intent::Apology && !indirect {
            let mut f = raw(
                Category::MainMessage,
                "late",
                vec![place.clone()],
                lang.reason("main_message_late", &[]),
            );
            f.priority = Priority::Normal;
            found.push(f);
        }
        main_message = Some(MainMessage {
            quote: text[place.clone()].to_owned(),
            start: map.char_at(place.start),
            end: map.char_at(place.end),
            early,
            uncertain: false,
        });
    }
    (found, main_message)
}

/// The reader as the reasons name them.
pub(super) fn reader(audience: Audience) -> String {
    en::rules().reason(&format!("reader_{}", audience.as_str()), &[])
}

/// What a tone answer means: a finding for a mismatch with words, and the verdict.
pub(super) fn tone_findings(audience: Audience, a: &ToneAnswer) -> (Option<Raw>, Tone) {
    let lang = en::rules();
    let reader = reader(audience);
    let rule = match a.tone {
        "demanding" => Some("demanding"),
        "blaming" => Some("blaming"),
        "too casual" => Some("too_casual"),
        "too formal" => Some("too_formal"),
        _ => None,
    };
    let own = lang.reason(
        &format!("tone_{}", rule.unwrap_or("fits")),
        &[("reader", &reader)],
    );
    let found = match (rule, &a.place) {
        (Some(rule), Some(place)) => {
            Some(raw(Category::Tone, rule, vec![place.clone()], own.clone()))
        }
        _ => None,
    };
    let tone = Tone {
        fits: rule.is_none(),
        reason: a.reason.clone().unwrap_or(own),
    };
    (found, tone)
}

/// The finding about short forms, for formal readers (FR-019); `within` limits the places.
pub(super) fn contractions_finding(
    checked: &Checked,
    audience: Audience,
    tone: Option<&str>,
    within: impl Fn(&Span) -> bool,
) -> Option<Raw> {
    if !matches!(audience, Audience::Manager | Audience::External) {
        return None;
    }
    let places: Vec<Span> = checked
        .contractions(tone)
        .into_iter()
        .filter(within)
        .collect();
    let first = places.first()?;
    let word = fold(&checked.doc.text[first.clone()]);
    let mut f = raw(
        Category::Tone,
        "contractions",
        places.clone(),
        en::rules().reason(
            "contractions",
            &[("reader", &reader(audience)), ("word", &word)],
        ),
    );
    f.priority = Priority::Low;
    Some(f)
}

/// The intent: the given one, the model's proposal when a chosen check needs it (FR-015), or
/// the one the kind of text suggests.
pub(super) fn intent_of(
    run: &mut Runner,
    req: &CheckRequest,
    settings: &WriteSettings,
    text_for_model: &str,
) -> std::result::Result<(Intent, bool), LlmError> {
    if let Some(i) = req.intent {
        return Ok((i, false));
    }
    let fallback = if settings.profile_for(req.profile, None, &req.text) == Profile::Email {
        Intent::Email
    } else {
        Intent::Report
    };
    if !super::plan::Kind::Intent.needed(&settings.off) {
        return Ok((fallback, false));
    }
    let asked = run.ask(Check::Intent, prompt::intent(text_for_model), parse_intent)?;
    Ok((asked.unwrap_or(fallback), true))
}

/// Runs the model part over `req.text`, or over its chosen sections. `on_step` gets the result
/// of each request as soon as it is there. Translation-only models are refused (FR-022);
/// cancelling returns [`LlmError::Cancelled`]. Texts up to [`SINGLE_REQUEST_CHARS`] are read
/// as in 008; longer ones and chosen sections part by part (specs/010-long-texts).
pub fn analyze(
    engine: &dyn LlmEngine,
    req: &CheckRequest,
    settings: &WriteSettings,
    cancel: &CancelFlag,
    on_step: &mut dyn FnMut(Step),
) -> std::result::Result<Analysis, LlmError> {
    super::validate_text(&req.text)?;
    let settings = &req.settings(settings);
    let region = super::long::Region::of(req, settings)?;
    validate_chars(region.chars)?;
    needs_general_model(engine)?;
    if region.long {
        return super::long::analyze(engine, req, settings, &region, cancel, on_step);
    }
    let text = req.text.as_str();
    let audience = req.audience.unwrap_or(settings.audience);
    let off = |c: Category| settings.off.contains(&c);
    let mut run = Runner {
        engine,
        cancel,
        answers: Vec::new(),
        skipped: Vec::new(),
    };
    let mut to = Findings::new(req, &settings.off);
    let mut findings: Vec<Finding> = Vec::new();

    let (intent, proposed) = intent_of(&mut run, req, settings, text)?;
    if req.intent.is_some() || proposed {
        on_step(Step::Intent { intent, proposed });
    }
    let checked = Checked::new(text, req.shape(intent.profile() == Profile::Email));

    let mut main_message = None;
    if !(off(Category::MissingPart) && off(Category::MainMessage)) {
        let answer = run.ask(Check::Parts, prompt::parts(intent, text), |raw| {
            checked.parts(intent, raw)
        })?;
        if let Some(a) = answer {
            let (found, m) = parts_findings(intent, req.indirect, a, text, &to.map);
            main_message = m;
            let found = to.add(found);
            findings.extend(found.iter().cloned());
            on_step(Step::Parts {
                main_message: main_message.clone(),
                findings: found,
            });
        }
    }

    let mut tone = None;
    if !off(Category::Tone) {
        let answer = run.ask(Check::Tone, prompt::tone(audience, text), |raw| {
            checked.tone(raw)
        })?;
        let mut found = Vec::new();
        if let Some(a) = &answer {
            let (f, t) = tone_findings(audience, a);
            found.extend(f);
            tone = Some(t);
        }
        found.extend(contractions_finding(
            &checked,
            audience,
            answer.as_ref().map(|a| a.tone),
            |_| true,
        ));
        let found = to.add(found);
        findings.extend(found.iter().cloned());
        if answer.is_some() || !found.is_empty() {
            on_step(Step::Tone {
                tone: tone.clone(),
                findings: found,
            });
        }
    }

    let mut not_run = Vec::new();
    if intent != Intent::Report
        && req
            .only
            .as_ref()
            .is_some_and(|o| o.contains(&Category::Report))
    {
        not_run.push(super::NotRun {
            check: Category::Report.as_str().into(),
            reason: "not_report".into(),
        });
    }
    if intent != Intent::Report || off(Category::Report) {
        // Nothing to compare.
    } else if checked.has_sections() {
        let answer = run.ask(Check::Overlap, prompt::overlap(text), |raw| {
            checked.overlap(raw)
        })?;
        if let Some(a) = answer {
            let found = a.map(|o| overlap_finding(&o));
            let found = to.add(found.into_iter().collect());
            findings.extend(found.iter().cloned());
            on_step(Step::Overlap { findings: found });
        }
    } else if !region.headings {
        // Without headings, the most similar paragraphs (specs/011-text-structure R8).
        let compared = parts::groups(text, &region.units, parts::GROUP_CHARS);
        for p in parts::pairs(text, &compared) {
            let (a, b) = (&compared[p.first], &compared[p.second]);
            let both = format!("{}\n\n{}", a.text(text), b.text(text));
            let answer = run.ask(Check::Overlap, prompt::overlap(&both), |raw| {
                checked.pair(raw, a, b, p.sure())
            })?;
            let Some(Some(o)) = answer else { continue };
            let found = to.add(vec![repeat_finding(&o, [a, b], &to.places)]);
            findings.extend(found.iter().cloned());
            on_step(Step::Overlap { findings: found });
        }
    }

    if !off(Category::Grammar) {
        for batch in checked.grammar_sentences().chunks(prompt::GRAMMAR_BATCH) {
            let Some(found) = grammar_batch(&mut run, text, batch)? else {
                continue;
            };
            let found = to.add(found);
            findings.extend(found.iter().cloned());
            on_step(Step::Grammar { findings: found });
        }
    }

    Ok(Analysis {
        intent,
        intent_proposed: proposed,
        audience,
        main_message,
        tone,
        findings,
        skipped: run.skipped,
        answers: run.answers,
        not_run,
        not_read: Vec::new(),
        sections: Vec::new(),
    })
}

/// The finding for two sections that say the same.
pub(super) fn overlap_finding(o: &OverlapAnswer) -> Raw {
    let [first, second] = &o.headings;
    let reason = en::rules().reason("overlap", &[("first", first), ("second", second)]);
    let mut f = raw(Category::Report, "overlap", o.places.to_vec(), reason);
    f.priority = Priority::Normal;
    f
}

/// The finding for two parts that say the same; those without a heading of their own are
/// named by their paragraph and its first words.
pub(super) fn repeat_finding(
    o: &OverlapAnswer,
    parts: [&SectionInfo; 2],
    places: &Whereabouts,
) -> Raw {
    if parts.iter().all(|p| p.paragraph.is_none()) {
        return overlap_finding(o);
    }
    let name = |i: usize| {
        let at = o.places[i].start;
        match places.paragraph_at(at) {
            Some(p) if parts[i].paragraph.is_some() => {
                format!("paragraph {} “{}”", p.number, p.beginning())
            }
            _ => format!("the section “{}”", o.headings[i]),
        }
    };
    let (mut first, second) = (name(0), name(1));
    first[..1].make_ascii_uppercase();
    let reason = en::rules().reason("overlap_parts", &[("first", &first), ("second", &second)]);
    let mut f = raw(Category::Report, "overlap", o.places.to_vec(), reason);
    f.priority = Priority::Normal;
    f
}

/// "Part 7" in a sentence of the model.
fn names_label(s: &str) -> bool {
    s.match_indices("Part ")
        .any(|(i, p)| s[i + p.len()..].starts_with(|c: char| c.is_ascii_digit()))
}

/// One grammar request for the sentences at `batch`; `None`: no readable answer.
pub(super) fn grammar_batch(
    run: &mut Runner,
    text: &str,
    batch: &[Span],
) -> std::result::Result<Option<Vec<Raw>>, LlmError> {
    let lang = en::rules();
    let sentences: Vec<&str> = batch.iter().map(|s| &text[s.clone()]).collect();
    let answer = run.ask(Check::Grammar, prompt::grammar(&sentences), |raw| {
        corrections(&sentences, raw)
    })?;
    Ok(answer.map(|answer| {
        answer
            .into_iter()
            .map(|c| {
                let reason = grammar_reason(lang, sentences[c.index], &c.corrected);
                let place = batch[c.index].clone();
                let mut f = raw(Category::Grammar, "sentence", vec![place], reason);
                f.suggestions = vec![c.corrected];
                f
            })
            .collect()
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_ignore_punctuation_and_case_but_not_word_borders() {
        let text = "Hi Ana,\n\nCould you please send me\nthe file? It’s late.";
        let q = Quotes::new(text);
        let f = |s: &str| q.find(s).into_iter().map(|r| &text[r]).collect::<Vec<_>>();
        assert_eq!(f("send me the file"), ["send me\nthe file?"]);
        assert_eq!(f("\"it's late.\""), ["It’s late."]);
        assert!(f("end me the file").is_empty());
        assert!(f("").is_empty() && f("...").is_empty());
        assert!(f("send him the file").is_empty());
    }

    #[test]
    fn reasons_name_the_change() {
        let r = |a: &str, b: &str| grammar_reason(en::rules(), a, b);
        let has = r("She have sent it.", "She has sent it.");
        assert!(has.contains("\"have\" should be \"has\""), "{has}");
        let a = r("I need new laptop today.", "I need a new laptop today.");
        assert!(a.contains("missing, \"a new\""), "{a}");
        let about = r("We discussed about the plan.", "We discussed the plan.");
        assert!(about.contains("\"about\" is not needed"), "{about}");
        let end = r("We discussed it about.", "We discussed it.");
        assert!(end.contains("\"about\""), "{end}");
    }

    #[test]
    fn word_changes_are_counted() {
        let n = |a: &str, b: &str| word_changes(&tokens(a), &tokens(b));
        assert_eq!(n("a b c", "a b c"), 0);
        assert_eq!(n("a b c", "a x c"), 1);
        assert_eq!(n("a b c", "a c"), 1);
        assert_eq!(n("", "a c"), 2);
        assert_eq!(n("I am working", "I have been working"), 2);
    }
}
