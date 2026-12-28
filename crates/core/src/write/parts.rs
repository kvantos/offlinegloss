//! Dividing long texts (specs/010-long-texts research R3–R6): sections for people, parts of
//! whole sections for the tone, the frame for the parts and the main message, and the pairs of
//! sections most likely to repeat each other. Where headings are missing, or a section is too
//! long, paragraphs take the place of sections (specs/011-text-structure R8). Pure functions;
//! every span is a byte range of the whole text, so answers are looked up and placed in the
//! whole text (FR-004).

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::analyze::{same_words, tokens};
use super::en;
use super::text::{Document, Shape, Span};
use crate::structure::{Format, Paragraph};
use crate::{CoreError, Result};

/// Largest tone part, in characters (R5).
pub const TONE_PART_CHARS: usize = 2_000;
/// Sections from the end in the frame (R3).
pub const FRAME_END_CHARS: usize = 1_500;
/// Opening of the frame, and the text of the intent request in the long path.
pub const OPENING_CHARS: usize = 2_000;
/// A first section with fewer letters than this is a title; the next one joins the opening.
const TITLE_CHARS: usize = 200;
/// Pairs asked, smallest similarity asked, similarity at which unplaced quotes still count (R4).
pub const PAIRS: usize = 6;
pub const PAIR_MIN: f32 = 0.25;
pub const PAIR_SURE: f32 = 0.5;
/// Sections that share this many figures are asked, and are sure, whatever their words: a
/// repeat in other words keeps its figures (research F2).
pub const PAIR_FIGURES: usize = 3;
/// Neighbouring paragraphs without a heading are compared as one up to this size (011 R8).
pub const GROUP_CHARS: usize = 600;

/// Words that say nothing about what a section is about.
const STOP_WORDS: &[&str] = &[
    "a", "about", "after", "all", "also", "an", "and", "any", "are", "as", "at", "be", "been",
    "before", "but", "by", "can", "could", "did", "do", "does", "each", "for", "from", "had",
    "has", "have", "he", "her", "his", "how", "if", "in", "into", "is", "it", "its", "more",
    "most", "no", "not", "of", "on", "one", "only", "or", "other", "our", "out", "she", "so",
    "some", "than", "that", "the", "their", "them", "then", "there", "these", "they", "this",
    "those", "to", "two", "up", "us", "was", "we", "were", "what", "when", "which", "who", "will",
    "with", "would", "you", "your",
];

/// A section for people and for dividing (data-model §2 Section).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectionInfo {
    pub number: usize,
    pub heading: String,
    /// The heading's words in the text; empty for section 0.
    pub heading_span: Span,
    pub span: Span,
    /// A summary or conclusion: it repeats the others on purpose.
    pub summary: bool,
    /// The paragraph it is or begins with, when a section is read by paragraph.
    pub paragraph: Option<usize>,
    /// The model reads `## Part 7` above it, because it has no heading. The number is never
    /// shown to the user.
    pub numbered: bool,
}

impl SectionInfo {
    fn label(&self) -> Option<usize> {
        self.paragraph.filter(|_| self.numbered)
    }

    /// The text the model gets.
    pub fn text(&self, full: &str) -> String {
        labelled(full[self.span.clone()].trim(), self.label())
    }
}

fn labelled(text: &str, label: Option<usize>) -> String {
    match label {
        Some(n) => format!("## Part {n}\n\n{text}"),
        None => text.to_owned(),
    }
}

/// Characters the label takes in the text the model gets; they count for its limits.
fn label_chars(label: Option<usize>) -> usize {
    label.map_or(0, |_| labelled("", label).len())
}

/// `quote` without a label from [`SectionInfo::text`] at its start, which a model may copy.
pub(super) fn without_label(quote: &str) -> Option<&str> {
    let rest = quote.trim_start().trim_start_matches('#').trim_start();
    let rest = rest.strip_prefix("Part ")?;
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    (digits > 0).then(|| rest[digits..].trim_start())
}

/// Sections as they are listed and chosen.
pub fn sections(doc: &Document) -> Vec<SectionInfo> {
    let lang = en::rules();
    doc.numbered_sections()
        .into_iter()
        .map(|s| {
            let heading = doc.text[s.heading.clone()].trim().to_owned();
            let summary = lang
                .summary_headings
                .iter()
                .any(|h| same_words(h, &heading));
            SectionInfo {
                number: s.number,
                heading,
                heading_span: s.heading,
                span: s.span,
                summary,
                paragraph: None,
                numbered: false,
            }
        })
        .collect()
}

/// The start of its first line, with the mark of a list item; an assumed paragraph begins
/// inside a line.
fn own_start(text: &str, p: &Paragraph) -> usize {
    if p.assumed {
        return p.span.start;
    }
    text[..p.span.start].rfind('\n').map_or(0, |i| i + 1)
}

/// One entry per paragraph of `section`. Together they cover it: what stands between two
/// paragraphs (tables, code) belongs to the first of them.
fn by_paragraph(doc: &Document, section: &SectionInfo, all: &[Paragraph]) -> Vec<SectionInfo> {
    let inside: Vec<&Paragraph> = all
        .iter()
        .filter(|p| section.span.contains(&p.span.start))
        .collect();
    inside
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let start = if i == 0 {
                section.span.start
            } else {
                own_start(doc.text, p)
            };
            let end = inside
                .get(i + 1)
                .map_or(section.span.end, |n| own_start(doc.text, n));
            SectionInfo {
                span: start..end,
                paragraph: Some(p.number),
                // The first one has the heading of the section, if there is one.
                numbered: i > 0 || section.number == 0,
                ..section.clone()
            }
        })
        .collect()
}

/// `sections` as the model reads them (011 R8): a text without headings, and a section too
/// long for one part, by paragraph; the others as they are.
pub fn reading(
    doc: &Document,
    sections: &[SectionInfo],
    headings: bool,
    paragraphs: &[Paragraph],
) -> Vec<SectionInfo> {
    let mut out = Vec::new();
    for s in sections {
        if !headings || chars(doc.text, &s.span) > TONE_PART_CHARS {
            let units = by_paragraph(doc, s, paragraphs);
            if units.len() > 1 {
                out.extend(units);
                continue;
            }
        }
        out.push(s.clone());
    }
    out
}

/// The chosen paragraphs as the model reads them: only their own lines.
pub fn chosen_paragraphs(
    doc: &Document,
    sections: &[SectionInfo],
    chosen: &[&Paragraph],
) -> Vec<SectionInfo> {
    chosen
        .iter()
        .filter_map(|p| {
            let section = sections.iter().find(|s| s.span.contains(&p.span.start))?;
            Some(SectionInfo {
                span: own_start(doc.text, p)..p.span.end,
                paragraph: Some(p.number),
                numbered: true,
                ..section.clone()
            })
        })
        .collect()
}

/// Neighbouring paragraphs of one section joined up to `max` characters, to compare them: a
/// single paragraph is too short to tell a repeat from the same subject (011 R8).
pub fn groups(text: &str, units: &[SectionInfo], max: usize) -> Vec<SectionInfo> {
    let mut out: Vec<SectionInfo> = Vec::new();
    for u in units {
        if u.numbered
            && let Some(last) = out.last_mut()
            && last.paragraph.is_some()
            && last.number == u.number
            && text[last.span.end..u.span.start].trim().is_empty()
            && chars(text, &(last.span.start..u.span.end)) <= max
        {
            last.span.end = u.span.end;
            continue;
        }
        out.push(u.clone());
    }
    out
}

/// Whether the text has headings besides a title, so that its sections mean something.
pub fn has_headings(sections: &[SectionInfo]) -> bool {
    sections.iter().filter(|s| s.number > 0).count() > 1
}

/// One section as `write sections` and `/v1/write/sections` list it; positions in characters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SectionListed {
    pub number: usize,
    pub heading: String,
    pub start: usize,
    pub end: usize,
    pub chars: usize,
}

/// The answer of `/v1/write/sections` (specs/010-long-texts contracts/http-api.md).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SectionsResult {
    pub chars: usize,
    pub sections: Vec<SectionListed>,
}

/// The request of `/v1/write/sections`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SectionsRequest {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<Format>,
}

/// The sections of `text`, instantly and without a model (FR-016).
pub fn list(text: &str, shape: impl Into<Shape>) -> crate::Result<SectionsResult> {
    let shape = shape.into();
    super::language_of(text, shape.format)?;
    let doc = Document::parse(text, shape);
    let map = super::text::CharMap::new(text);
    Ok(SectionsResult {
        chars: text.chars().count(),
        sections: sections(&doc)
            .into_iter()
            .map(|s| SectionListed {
                number: s.number,
                start: map.char_at(s.span.start),
                end: map.char_at(s.span.end),
                chars: chars(text, &s.span),
                heading: s.heading,
            })
            .collect(),
    })
}

/// A section named by its number or its heading (`--section`, API `sections`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SectionRef {
    Number(usize),
    Heading(String),
}

impl std::str::FromStr for SectionRef {
    type Err = String;
    fn from_str(s: &str) -> std::result::Result<Self, String> {
        let s = s.trim();
        if s.is_empty() {
            return Err("a section needs a number or a heading".into());
        }
        Ok(match s.parse() {
            Ok(n) => SectionRef::Number(n),
            Err(_) => SectionRef::Heading(s.to_owned()),
        })
    }
}

/// The section list as one line each, for error messages.
pub fn listing(sections: &[SectionInfo], text: &str) -> String {
    sections
        .iter()
        .map(|s| {
            let heading = if s.number == 0 {
                "(before the first heading)"
            } else {
                &s.heading
            };
            format!(
                "{:>3}  {heading}  ({} characters)",
                s.number,
                chars(text, &s.span)
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The numbers of the chosen sections, in text order and without duplicates. A number that
/// does not exist or a heading that matches none or several is an error with the list (US3.5).
pub fn choose(sections: &[SectionInfo], text: &str, refs: &[SectionRef]) -> Result<Vec<usize>> {
    let fail = |what: String| {
        CoreError::InvalidInput(format!(
            "{what}. The sections are:\n{}",
            listing(sections, text)
        ))
    };
    let mut out = BTreeSet::new();
    for r in refs {
        let found: Vec<usize> = match r {
            SectionRef::Number(n) => sections
                .iter()
                .filter(|s| s.number == *n)
                .map(|s| s.number)
                .collect(),
            SectionRef::Heading(h) => sections
                .iter()
                .filter(|s| s.number > 0 && same_words(&s.heading, h))
                .map(|s| s.number)
                .collect(),
        };
        match (found.as_slice(), r) {
            ([n], _) => {
                out.insert(*n);
            }
            ([], SectionRef::Number(n)) => return Err(fail(format!("there is no section {n}"))),
            ([], SectionRef::Heading(h)) => {
                return Err(fail(format!("no section has the heading \"{h}\"")));
            }
            (_, _) => {
                return Err(fail(format!(
                    "more than one section has the heading \"{}\"; choose it by number",
                    match r {
                        SectionRef::Heading(h) => h.as_str(),
                        SectionRef::Number(_) => "",
                    }
                )));
            }
        }
    }
    Ok(out.into_iter().collect())
}

/// Characters of `span` in `text`.
pub fn chars(text: &str, span: &Span) -> usize {
    text[span.clone()].chars().count()
}

/// What one request reads: pieces of the whole text in order (data-model §2 Part).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    pub spans: Vec<Span>,
    /// Per span the number the model reads above it.
    labels: Vec<Option<usize>>,
    /// Numbers of the sections it touches.
    pub sections: Vec<usize>,
    /// The same, each with the first paragraph the model reads by its number.
    pub places: Vec<PlaceRead>,
}

/// A section, or a paragraph of it, that a request reads.
pub type PlaceRead = (usize, Option<usize>);

impl Piece {
    fn empty() -> Self {
        Piece {
            spans: Vec::new(),
            labels: Vec::new(),
            sections: Vec::new(),
            places: Vec::new(),
        }
    }

    /// The text the model gets: the pieces, a blank line between them.
    pub fn text(&self, full: &str) -> String {
        self.spans
            .iter()
            .zip(&self.labels)
            .map(|(s, label)| (full[s.clone()].trim(), *label))
            .filter(|(s, _)| !s.is_empty())
            .map(|(s, label)| labelled(s, label))
            .collect::<Vec<_>>()
            .join("\n\n")
    }

    pub fn chars(&self, full: &str) -> usize {
        self.spans.iter().map(|s| chars(full, s)).sum()
    }

    /// Whether `at` (a byte position) is inside one of its pieces.
    pub fn contains(&self, at: usize) -> bool {
        self.spans.iter().any(|s| s.contains(&at))
    }

    fn push(&mut self, span: Span, section: usize, label: Option<usize>) {
        match self.spans.last_mut() {
            Some(last) if last.end == span.start && label.is_none() => last.end = span.end,
            _ => {
                self.spans.push(span);
                self.labels.push(label);
            }
        }
        if self.sections.last() != Some(&section) {
            self.sections.push(section);
            self.places.push((section, label));
        }
    }
}

/// `span` divided between paragraphs, and a paragraph longer than `max` between sentences
/// (lines when it has no sentences); never inside a sentence (FR-002). The pieces cover
/// `span` without gaps.
pub fn units(doc: &Document, span: &Span, max: usize) -> Vec<Span> {
    let text = doc.text;
    if chars(text, span) <= max {
        return vec![span.clone()];
    }
    let mut out = Vec::new();
    for para in paragraphs(text, span) {
        if chars(text, &para) <= max {
            out.push(para);
            continue;
        }
        let mut cuts: Vec<usize> = doc
            .sentences()
            .map(|(_, s)| s.span.start)
            .filter(|&at| at > para.start && at < para.end)
            .collect();
        if cuts.is_empty() {
            cuts = text[para.clone()]
                .match_indices('\n')
                .map(|(i, _)| para.start + i + 1)
                .filter(|&at| at < para.end)
                .collect();
        }
        let mut start = para.start;
        for at in cuts.into_iter().chain([para.end]) {
            if at > start {
                out.push(start..at);
                start = at;
            }
        }
    }
    out
}

/// Paragraphs of `span`, each with the blank lines after it; they cover `span`.
fn paragraphs(text: &str, span: &Span) -> Vec<Span> {
    let part = &text[span.clone()];
    let mut out = Vec::new();
    let (mut start, mut pos) = (0, 0);
    let (mut after_blank, mut had_text) = (false, false);
    for line in part.split_inclusive('\n') {
        let blank = line.trim().is_empty();
        if !blank && after_blank && had_text {
            out.push(span.start + start..span.start + pos);
            start = pos;
        }
        had_text |= !blank;
        after_blank = blank;
        pos += line.len();
    }
    out.push(span.start + start..span.end);
    out
}

/// Tone parts: whole sections in order while they fit in `max` characters; longer sections
/// divided by [`units`] (R5).
pub fn tone_parts(doc: &Document, sections: &[SectionInfo], max: usize) -> Vec<Piece> {
    let text = doc.text;
    let mut out: Vec<Piece> = Vec::new();
    let mut size = 0;
    for s in sections {
        for u in units(doc, &s.span, max) {
            let label = s.label().filter(|_| u.start == s.span.start);
            let n = chars(text, &u) + label_chars(label);
            match out.last_mut() {
                Some(p) if size + n <= max => {
                    p.push(u, s.number, label);
                    size += n;
                }
                _ => {
                    let mut p = Piece::empty();
                    p.push(u, s.number, label);
                    out.push(p);
                    size = n;
                }
            }
        }
    }
    out.retain(|p| p.text(text).chars().any(char::is_alphanumeric));
    out
}

/// Units from the start of `sections` while they fit in `max` (at least one) and end
/// before `until`.
fn leading(doc: &Document, sections: &[SectionInfo], max: usize, until: usize) -> Piece {
    let mut p = Piece::empty();
    let mut size = 0;
    'outer: for s in sections {
        for u in units(doc, &s.span, max) {
            let label = s.label().filter(|_| u.start == s.span.start);
            let n = chars(doc.text, &u) + label_chars(label);
            if u.end > until || (size + n > max && !p.spans.is_empty()) {
                break 'outer;
            }
            p.push(u, s.number, label);
            size += n;
        }
    }
    p
}

/// The opening of the text: the first section, and the next one too when the first is only
/// a title; at most `max` characters, cut between paragraphs or sentences.
pub fn opening(doc: &Document, sections: &[SectionInfo], max: usize) -> Piece {
    opening_until(doc, sections, max, doc.text.len())
}

fn opening_until(doc: &Document, sections: &[SectionInfo], max: usize, until: usize) -> Piece {
    let letters = |s: &SectionInfo| {
        doc.text[s.span.clone()]
            .chars()
            .filter(|c| c.is_alphanumeric())
            .count()
    };
    let n = match sections.first() {
        Some(first) if letters(first) < TITLE_CHARS => 2,
        _ => 1,
    };
    leading(doc, &sections[..n.min(sections.len())], max, until)
}

/// The frame of R3: whole sections from the end while they fit in `end_max` (when the last
/// section alone is longer, its last paragraphs or sentences), and the opening before them.
/// Nothing is taken twice.
pub fn frame(doc: &Document, sections: &[SectionInfo], end_max: usize) -> Piece {
    let text = doc.text;
    // The first section is the opening's; the ending never takes it whole.
    let last_ones = if sections.len() > 1 {
        &sections[1..]
    } else {
        sections
    };
    let mut ending: Vec<(Span, &SectionInfo)> = Vec::new();
    let mut size = 0;
    for s in last_ones.iter().rev() {
        let n = chars(text, &s.span) + label_chars(s.label());
        if size + n > end_max {
            if ending.is_empty() {
                for u in units(doc, &s.span, end_max).into_iter().rev() {
                    let n = chars(text, &u);
                    if size + n > end_max && !ending.is_empty() {
                        break;
                    }
                    ending.push((u, s));
                    size += n;
                }
            }
            break;
        }
        ending.push((s.span.clone(), s));
        size += n;
    }
    let until = ending.last().map_or(text.len(), |(s, _)| s.start);
    let mut p = opening_until(doc, sections, OPENING_CHARS, until);
    for (span, s) in ending.into_iter().rev() {
        let label = s.label().filter(|_| span.start == s.span.start);
        p.push(span, s.number, label);
    }
    p
}

/// Two own sections and how many words they share (data-model §2 Pair).
#[derive(Debug, Clone, PartialEq)]
pub struct Pair {
    /// Indexes into the sections given to [`pairs`], first < second.
    pub first: usize,
    pub second: usize,
    pub similarity: f32,
    /// Figures both have ([`figures_of`]).
    pub figures: usize,
}

impl Pair {
    /// So much in common that quotes that cannot be placed still count.
    pub fn sure(&self) -> bool {
        self.similarity >= PAIR_SURE || self.figures >= PAIR_FIGURES
    }

    /// Words first; every shared figure counts like a tenth of the words.
    fn rank(&self) -> f32 {
        self.similarity + self.figures as f32 * 0.1
    }
}

/// Figures that say something about a section: two or more digits, no years. Dates and small
/// counts are in too many sections.
fn figures_of(text: &str, span: &Span) -> BTreeSet<String> {
    text[span.clone()]
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()))
        .filter(|w| {
            w.chars()
                .all(|c| c.is_ascii_digit() || matches!(c, '.' | ','))
        })
        .filter(|w| w.chars().filter(char::is_ascii_digit).count() >= 2)
        .filter(|w| !(w.len() == 4 && (w.starts_with("19") || w.starts_with("20"))))
        .map(|w| w.replace(',', ""))
        .collect()
}

fn words_of(text: &str, span: &Span, heading: &str) -> BTreeSet<String> {
    let mut words: BTreeSet<String> = tokens(&text[span.clone()])
        .into_iter()
        .map(|(w, _)| w)
        .filter(|w| w.chars().count() > 1 && !STOP_WORDS.contains(&w.as_str()))
        .collect();
    // The heading's words are counted once, like the others.
    for (w, _) in tokens(heading) {
        words.insert(w);
    }
    words
}

/// The [`PAIRS`] pairs of own sections (no summary, not an introduction) with the most in common:
/// at least [`PAIR_MIN`] of their words or [`PAIR_FIGURES`] figures; ties in text order (R4, F2).
pub fn pairs(text: &str, sections: &[SectionInfo]) -> Vec<Pair> {
    let own: Vec<(usize, BTreeSet<String>, BTreeSet<String>)> = sections
        .iter()
        .enumerate()
        .filter(|(_, s)| (s.number > 0 || s.numbered) && !s.summary)
        .map(|(i, s)| {
            let heading = if s.numbered { "" } else { &s.heading };
            let words = words_of(text, &s.span, heading);
            (i, words, figures_of(text, &s.span))
        })
        .collect();
    let mut out = Vec::new();
    for (x, (i, a, a_figures)) in own.iter().enumerate() {
        for (j, b, b_figures) in &own[x + 1..] {
            let union = a.union(b).count();
            if union == 0 {
                continue;
            }
            let similarity = a.intersection(b).count() as f32 / union as f32;
            let figures = a_figures.intersection(b_figures).count();
            if similarity >= PAIR_MIN || figures >= PAIR_FIGURES {
                out.push(Pair {
                    first: *i,
                    second: *j,
                    similarity,
                    figures,
                });
            }
        }
    }
    out.sort_by(|p, q| {
        q.rank()
            .total_cmp(&p.rank())
            .then((p.first, p.second).cmp(&(q.first, q.second)))
    });
    out.truncate(PAIRS);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(text: &str) -> Document<'_> {
        Document::parse(text, false)
    }

    fn report() -> String {
        let mut t = String::from("# Annual report\n\nThis report explains our year.\n\n");
        for (h, n) in [("Team", 3), ("Costs", 12), ("Plans", 2), ("Summary", 1)] {
            t.push_str(&format!("## {h}\n\n"));
            for i in 0..n {
                t.push_str(&format!(
                    "In {h} paragraph {i} we wrote one sentence. And a second one here.\n\n"
                ));
            }
        }
        t
    }

    #[test]
    fn units_split_between_paragraphs_then_sentences() {
        let t = "First paragraph here.\n\nSecond one. It has two sentences.\n\n  \n\nThird.";
        let d = doc(t);
        let all = 0..t.len();
        assert_eq!(units(&d, &all, 1000), std::slice::from_ref(&all));
        let u = units(&d, &all, 40);
        assert_eq!(u.len(), 3);
        assert_eq!(u.first().unwrap().start, 0);
        assert_eq!(u.last().unwrap().end, t.len());
        for w in u.windows(2) {
            assert_eq!(w[0].end, w[1].start);
        }
        let u = units(&d, &all, 15);
        let texts: Vec<&str> = u.iter().map(|s| t[s.clone()].trim()).collect();
        assert!(texts.contains(&"Second one."), "{texts:?}");
        assert!(texts.contains(&"It has two sentences."), "{texts:?}");
    }

    #[test]
    fn tone_parts_are_whole_sections_up_to_the_limit() {
        let t = report();
        let d = doc(&t);
        let s = sections(&d);
        let parts = tone_parts(&d, &s, 400);
        for p in &parts {
            assert!(p.chars(&t) <= 400, "{}", p.chars(&t));
        }
        // Every byte of the text is in exactly one part.
        let mut covered: Vec<Span> = parts.iter().flat_map(|p| p.spans.clone()).collect();
        covered.sort_by_key(|s| s.start);
        assert_eq!(covered.first().unwrap().start, 0);
        assert_eq!(covered.last().unwrap().end, t.len());
        for w in covered.windows(2) {
            assert_eq!(w[0].end, w[1].start);
        }
        // The long section "Costs" is divided, the short ones are joined.
        assert!(parts.iter().filter(|p| p.sections == [3]).count() >= 2);
        assert!(parts.iter().any(|p| p.sections.len() > 1));
    }

    #[test]
    fn the_frame_is_the_opening_and_the_end() {
        let t = report();
        let d = doc(&t);
        let s = sections(&d);
        let f = frame(&d, &s, 300);
        let text = f.text(&t);
        assert!(text.starts_with("# Annual report"));
        assert!(text.contains("This report explains our year."));
        assert!(text.contains("## Summary"));
        assert!(!text.contains("Costs paragraph 5"));
        assert_eq!(f.sections.first(), Some(&1));
        assert_eq!(f.sections.last(), Some(&5));
        // No byte twice.
        for w in f.spans.windows(2) {
            assert!(w[0].end <= w[1].start);
        }
        // A last section longer than the budget gives its last sentences.
        let long = format!(
            "# R\n\nIntro words of the text here.\n\n## End\n\n{}",
            "Last words. ".repeat(300)
        );
        let d = doc(&long);
        let f = frame(&d, &sections(&d), 200);
        assert!(f.text(&long).ends_with("Last words."));
        assert!(f.text(&long).contains("Intro words"));
        assert!(f.chars(&long) <= OPENING_CHARS + 200);
        for w in f.spans.windows(2) {
            assert!(w[0].end <= w[1].start);
        }
    }

    #[test]
    fn pairs_rank_sections_that_share_words() {
        let t = "# R\n\nIntro.\n\n## Billing system\n\nThe new billing system sent invoices late, and customers called about invoices.\n\n## Team\n\nEleven agents worked in the team this year.\n\n## Invoice questions\n\nCustomers called about late invoices from the billing system.\n\n## Summary\n\nThe billing system sent invoices late.\n";
        let d = doc(t);
        let s = sections(&d);
        let p = pairs(t, &s);
        assert_eq!(p.len(), 1, "{p:?}");
        assert_eq!(s[p[0].first].heading, "Billing system");
        assert_eq!(s[p[0].second].heading, "Invoice questions");
        assert!(p[0].similarity >= PAIR_MIN);
    }

    /// F2: "Billing questions" tells the facts of "Billing system" in other words.
    #[test]
    fn pairs_with_the_same_figures_are_asked() {
        let t = "# R\n\nIntro.\n\n## Billing system\n\nThe tool started in 2026. We received 1,900 requests about invoices; 310 customers said that theirs was wrong, and in 120 cases they were right.\n\n## Team\n\nIn 2026 the team had 12 agents and 19 desks.\n\n## Complaints\n\nPeople wrote 1,900 times. Of 310 complaints, 120 were justified.\n";
        let d = doc(t);
        let s = sections(&d);
        let p = pairs(t, &s);
        assert_eq!(p.len(), 1, "{p:?}");
        assert_eq!(s[p[0].second].heading, "Complaints");
        assert!(p[0].similarity < PAIR_MIN && p[0].figures == 3 && p[0].sure());
        let all = 0..t.len();
        let f = figures_of(t, &all);
        assert_eq!(
            f.iter().collect::<Vec<_>>(),
            ["12", "120", "19", "1900", "310"]
        );
    }

    fn paragraphs_of(text: &str) -> Vec<Paragraph> {
        crate::write::text::numbered(text, Format::default()).paragraphs()
    }

    /// 011 R8: without headings, paragraphs take the place of sections.
    #[test]
    fn paragraphs_are_read_where_headings_are_missing() {
        let t = report();
        let plain: String = t
            .split("\n\n")
            .filter(|b| !b.starts_with('#'))
            .collect::<Vec<_>>()
            .join("\n\n");
        let d = doc(&plain);
        let s = sections(&d);
        assert!(!has_headings(&s));
        let units = reading(&d, &s, false, &paragraphs_of(&plain));
        assert_eq!(units.len(), 19);
        assert!(units.iter().all(|u| u.numbered));
        // They cover the text, and tone parts are whole paragraphs up to the limit.
        assert_eq!(units[0].span.start, 0);
        assert_eq!(units[18].span.end, plain.len());
        assert!(units.windows(2).all(|w| w[0].span.end == w[1].span.start));
        let parts = tone_parts(&d, &units, 400);
        assert!(parts.len() > 2);
        for p in &parts {
            assert!(p.chars(&plain) <= 400);
            assert!(p.text(&plain).starts_with("## Part "));
            assert_eq!(p.text(&plain).matches("## Part ").count(), p.spans.len());
        }
        // Groups are whole neighbouring paragraphs up to the limit, with one number.
        let groups = groups(&plain, &units, GROUP_CHARS);
        assert!(groups.len() < units.len());
        for g in &groups {
            assert!(chars(&plain, &g.span) <= GROUP_CHARS);
            assert_eq!(g.text(&plain).matches("## Part ").count(), 1);
        }
        let joined: usize = groups.iter().map(|g| g.span.len()).sum();
        assert_eq!(joined, plain.len());
    }

    #[test]
    fn with_headings_only_long_sections_are_read_by_paragraph() {
        let t = report();
        let d = doc(&t);
        let s = sections(&d);
        let all = paragraphs_of(&t);
        assert_eq!(reading(&d, &s, true, &all), s, "as in 010");
        assert_eq!(groups(&t, &s, GROUP_CHARS), s);

        let para = "We wrote this sentence to fill the long section of the text. ".repeat(9);
        let long = format!(
            "# R\n\nIntro.\n\n## Costs\n\n{para}\n\n{para}\n\n{para}\n\n{para}\n\n## Team\n\nWords."
        );
        let d = doc(&long);
        let s = sections(&d);
        let units = reading(&d, &s, true, &paragraphs_of(&long));
        assert_eq!(units.len(), s.len() + 3);
        let costs: Vec<_> = units.iter().filter(|u| u.heading == "Costs").collect();
        assert!(!costs[0].numbered && costs[0].text(&long).starts_with("## Costs"));
        assert!(costs[1].text(&long).starts_with("## Part 3"));
        // No group goes over a heading.
        for g in groups(&long, &units, 5_000) {
            assert!(g.text(&long).matches("\n## ").count() == 0);
        }
    }

    #[test]
    fn labels_are_taken_off_quotes() {
        assert_eq!(without_label("## Part 7\n\nWe met."), Some("We met."));
        assert_eq!(without_label("Part 12: We met."), Some(": We met."));
        assert_eq!(without_label("We met in Part 7"), None);
        assert_eq!(without_label("Part of it"), None);
    }

    #[test]
    fn sections_are_chosen_by_number_or_heading() {
        let t = "Intro.\n\n# One\n\nText.\n\n# Two words\n\nText.\n\n# One\n\nAgain.";
        let d = doc(t);
        let s = sections(&d);
        let ok = |r: &[SectionRef]| choose(&s, t, r).unwrap();
        assert_eq!(ok(&[SectionRef::Number(2), SectionRef::Number(0)]), [0, 2]);
        assert_eq!(
            ok(&["two-words".parse().unwrap(), SectionRef::Number(2)]),
            [2]
        );
        let err = |r: &[SectionRef]| choose(&s, t, r).unwrap_err().to_string();
        assert!(err(&[SectionRef::Number(9)]).contains("no section 9"));
        assert!(err(&["One".parse().unwrap()]).contains("by number"));
        assert!(err(&["Three".parse().unwrap()]).contains("Two words"));
    }
}
