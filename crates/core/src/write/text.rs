//! The text as blocks, sentences and words with byte positions (research R2). Built once
//! per check; every rule works on it. Lines, sentences and paragraphs come from
//! [`structure`]; here are the parts of an email, the words and the figures.

use super::{WriteSettings, en};
use crate::api::{BreaksResult, HeadingInfo, ParagraphInfo, StructureResult};
use crate::structure::breaks::{Proposal, Size};
use crate::structure::lang::Function;
use crate::structure::{
    self, Format, Language, Languages, Limit, Line, Paragraph, Reading, breaks, format, paragraphs,
    sentences,
};

pub use crate::structure::Span;
use crate::structure::trim;

/// The text as its paragraphs are numbered, everywhere the same, whatever the check is told:
/// the parts of an email have no number when the text begins like one.
pub fn numbered(text: &str, format: Format) -> Document<'_> {
    let first = text.trim_start().lines().next().unwrap_or("").trim_end();
    let email = has_subject(text) || first.ends_with([',', '!']) && is_greeting(first);
    Document::parse(text, Shape { email, format })
}

/// `text structure`: the paragraphs with the numbers that findings and `--paragraph` use. A
/// text in another language is refused (specs/011-text-structure data-model §8).
pub fn structure_of(text: &str, format: Format) -> crate::Result<StructureResult> {
    structure::validate(text)?;
    let languages = Languages::builtin();
    let lang = languages
        .recognise_file(text, format)
        .ok_or_else(|| languages.not_supported())?;
    let doc = numbered(text, format);
    let map = CharMap::new(text);
    Ok(StructureResult {
        chars: text.chars().count(),
        lang: lang.code.to_owned(),
        looks_raw: structure::repair::looks_raw(text, format, languages),
        headings: doc
            .blocks
            .iter()
            .filter(|b| b.kind == BlockKind::Heading)
            .map(|b| HeadingInfo {
                text: text[b.span.clone()].to_owned(),
                start: map.char_at(b.span.start),
                end: map.char_at(b.span.end),
            })
            .filter(|h| h.text.contains(char::is_alphanumeric))
            .collect(),
        paragraphs: doc
            .paragraphs()
            .into_iter()
            .map(|p| {
                let (start, end) = (map.char_at(p.span.start), map.char_at(p.span.end));
                ParagraphInfo {
                    number: p.number,
                    kind: p.kind,
                    start,
                    end,
                    chars: end - start,
                    sentences: p.sentences,
                    first_words: p.first_words,
                    heading: p.heading,
                    lang: p.lang.map(str::to_owned),
                    assumed: p.assumed,
                }
            })
            .collect(),
    })
}

/// `text breaks`: places where new paragraphs could start, for people to accept or skip. The
/// text is not changed; [`structure::breaks::accept`] does that. The limits are the user's.
pub fn breaks_of(
    text: &str,
    format: Format,
    settings: &WriteSettings,
) -> crate::Result<BreaksResult> {
    breaks_in(text, format, settings, &[])
}

/// As [`breaks_of`], only in the `chosen` paragraphs; none chosen: in all. The ids are those of
/// the whole list.
pub fn breaks_in(
    text: &str,
    format: Format,
    settings: &WriteSettings,
    chosen: &[structure::ParagraphChoice],
) -> crate::Result<BreaksResult> {
    structure::validate(text)?;
    let languages = Languages::builtin();
    let lang = languages
        .recognise_file(text, format)
        .ok_or_else(|| languages.not_supported())?;
    lang.require(Function::Breaks)?;
    let doc = numbered(text, format);
    let (blocks, reading) = (doc.structure_blocks(), doc.reading());
    let paragraphs = paragraphs::number(text, &blocks, &reading);
    let chosen: Vec<usize> = paragraphs::choose(&paragraphs, chosen)?
        .iter()
        .map(|p| p.number)
        .collect();
    let mut found = breaks::propose(
        text,
        &blocks,
        &paragraphs,
        &reading,
        settings
            .limits(settings.profile_for(None, None, text))
            .paragraph(),
    );
    if !chosen.is_empty() {
        found.retain(|b| chosen.contains(&b.paragraph));
    }
    Ok(BreaksResult {
        lang: lang.code.to_owned(),
        breaks: found,
    })
}

/// How a text is read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Shape {
    /// Look for a greeting, a closing and a signature.
    pub email: bool,
    pub format: Format,
}

impl From<bool> for Shape {
    /// `email`, in the format every text has without a file name.
    fn from(email: bool) -> Self {
        Self {
            email,
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockKind {
    /// First line `Subject: …`; the span is what follows the colon.
    Subject,
    Greeting,
    Closing,
    Signature,
    Paragraph,
    Heading,
    ListItem,
    /// `>` lines; not checked and not counted.
    Quoted,
    /// Code fences and tables; not checked and not counted.
    Code,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WordKind {
    Word,
    /// Has digits: figures, dates, `Q3`.
    Number,
    /// Link, address, path or inline code; not checked and not counted.
    Opaque,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Word {
    pub span: Span,
    pub kind: WordKind,
    /// Lowercase with straight apostrophes, for matching.
    pub lower: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sentence {
    pub span: Span,
    pub words: Vec<Word>,
}

impl Sentence {
    /// Words that count toward the length.
    pub fn len(&self) -> usize {
        self.words
            .iter()
            .filter(|w| w.kind != WordKind::Opaque)
            .count()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Flesch–Kincaid grade of this sentence.
    pub fn grade(&self) -> f32 {
        grade(1, self.len(), self.syllables())
    }

    fn syllables(&self) -> usize {
        self.words
            .iter()
            .filter(|w| w.kind != WordKind::Opaque)
            .map(|w| syllables(&w.lower))
            .sum()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub kind: BlockKind,
    pub span: Span,
    /// Number of marks before a heading; 0 for a short line of its own.
    pub level: usize,
    /// Empty for blocks that are only looked at as a whole.
    pub sentences: Vec<Sentence>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stats {
    pub sentences: usize,
    pub words: usize,
    pub grade: f32,
    pub reading_secs: u32,
}

#[derive(Debug, Clone)]
pub struct Document<'a> {
    pub text: &'a str,
    pub shape: Shape,
    pub blocks: Vec<Block>,
}

/// A paragraph that is longer than its limit.
#[derive(Debug, Clone)]
pub(super) struct LongParagraph {
    pub span: Span,
    pub size: Size,
    /// Whether its words are divided by spaces; else its length is told in characters.
    pub spaces: bool,
    /// The best one first.
    pub breaks: Vec<Proposal>,
}

/// Breaks shown for one paragraph; the review asks again when the rest is still too long.
const BEST_BREAKS: usize = 3;

/// A heading and what stands under it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    pub heading: Span,
    /// Up to the next heading.
    pub body: Span,
}

/// A part of the whole text for people: number, heading and place (010 data-model §2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NumberedSection {
    pub number: usize,
    /// The heading's words; empty for section 0.
    pub heading: Span,
    /// From the start of the heading line to the next section.
    pub span: Span,
}

/// Whether the first line is `Subject: …`.
pub fn has_subject(text: &str) -> bool {
    text.trim_start()
        .get(..8)
        .is_some_and(|s| s.eq_ignore_ascii_case("subject:"))
}

impl<'a> Document<'a> {
    /// `shape`: whether it is an email, and the kind of file.
    pub fn parse(text: &'a str, shape: impl Into<Shape>) -> Self {
        let shape = shape.into();
        let lines = format::lines(text, shape.format);
        let mut groups = structure::groups(&lines);
        let reader = Reader::new(text, shape.format);
        let mut blocks: Vec<Block> = Vec::new();
        if has_subject(text)
            && let Some(first) = groups.first_mut()
        {
            let l = first.lines.remove(0);
            blocks.push(Block::plain(
                BlockKind::Subject,
                trim(text, l.start + 8..l.end),
            ));
            if first.lines.is_empty() {
                groups.remove(0);
            }
        }
        // A single line is the text to check, not its heading.
        let alone = groups.len() == 1;
        if shape.email
            && let Some(first) = groups.first_mut()
            && first.kind == structure::BlockKind::Paragraph
            && is_greeting(&text[first.lines[0].clone()])
        {
            let l = first.lines.remove(0);
            blocks.push(Block::plain(BlockKind::Greeting, l));
            if first.lines.is_empty() {
                groups.remove(0);
            }
        }
        for g in &groups {
            let mut b = reader.block(g);
            if !shape.email && !alone && structure::is_short_line(text, g, shape.format) {
                b.kind = BlockKind::Heading;
            }
            blocks.push(b);
        }
        let mut doc = Self {
            text,
            shape,
            blocks,
        };
        if shape.email {
            doc.find_closing(&lines);
        }
        doc
    }

    /// The blocks that are paragraphs or stand between them; not the subject, greeting,
    /// closing and signature of an email.
    fn structure_blocks(&self) -> Vec<structure::Block> {
        self.blocks
            .iter()
            .filter_map(|b| {
                Some(structure::Block {
                    kind: match b.kind {
                        BlockKind::Paragraph => structure::BlockKind::Paragraph,
                        BlockKind::Heading => structure::BlockKind::Heading,
                        BlockKind::ListItem => structure::BlockKind::Item,
                        BlockKind::Quoted => structure::BlockKind::Quotation,
                        BlockKind::Code => structure::BlockKind::Fixed,
                        BlockKind::Subject
                        | BlockKind::Greeting
                        | BlockKind::Closing
                        | BlockKind::Signature => return None,
                    },
                    span: b.span.clone(),
                    level: b.level,
                    sentences: b.sentences.iter().map(|s| s.span.clone()).collect(),
                })
            })
            .collect()
    }

    /// The paragraphs over `limit`, each with its best breaks (specs/011-text-structure FR-018).
    pub(super) fn long_paragraphs(&self, limit: Limit) -> Vec<LongParagraph> {
        let r = self.reading();
        let mut out = Vec::new();
        for b in self.structure_blocks() {
            let s = &self.text[b.span.clone()];
            let lang = r.languages.of_paragraph(s, r.whole).or(r.whole);
            let Some(lang) = lang.filter(|l| l.can(Function::LongParagraph)) else {
                continue;
            };
            let size = Size {
                sentences: b.sentences.len(),
                words: breaks::words(s, lang),
            };
            if b.kind != structure::BlockKind::Paragraph || !limit.is_passed(size) {
                continue;
            }
            let mut best = breaks::of_block(self.text, &b, &r, limit);
            best.sort_by(|a, b| b.change.total_cmp(&a.change));
            best.truncate(BEST_BREAKS);
            out.push(LongParagraph {
                span: b.span,
                size,
                spaces: lang.space_between_sentences,
                breaks: best,
            });
        }
        out
    }

    /// The limits of an email count only with a subject line, as for the kind of a text.
    fn reading(&self) -> Reading<'static> {
        let languages = Languages::builtin();
        Reading {
            languages,
            whole: languages.recognise_file(self.text, self.shape.format),
            format: self.shape.format,
            limit: if has_subject(self.text) {
                Limit::EMAIL
            } else {
                Limit::OTHER
            },
        }
    }

    /// The paragraphs with their numbers. The subject, greeting, closing and signature of an
    /// email have none (specs/011-text-structure data-model §4).
    pub fn paragraphs(&self) -> Vec<Paragraph> {
        paragraphs::number(self.text, &self.structure_blocks(), &self.reading())
    }

    /// Splits off a closing such as `Best regards,` and what follows it.
    fn find_closing(&mut self, lines: &[Line]) {
        let text = self.text;
        let body: Vec<&Line> = lines
            .iter()
            .filter(|l| !l.is_blank())
            .filter(|l| {
                self.blocks.iter().any(|b| {
                    matches!(b.kind, BlockKind::Paragraph | BlockKind::Heading)
                        && b.span.start <= l.span.start
                        && l.span.end <= b.span.end
                })
            })
            .collect();
        // A signature has a few short lines, so the closing is near the end.
        let closing = body
            .iter()
            .rev()
            .take(8)
            .find(|l| is_closing(l.text(text)))
            .map(|l| l.span.clone());
        if let Some(c) = closing {
            self.cut_from(c.start);
            self.blocks
                .push(Block::plain(BlockKind::Closing, c.clone()));
            let rest: Vec<&Line> = lines
                .iter()
                .filter(|l| l.span.start >= c.end && !l.span.is_empty())
                .collect();
            // Quoted replies below the signature are skipped like everywhere.
            let own = rest
                .iter()
                .position(|l| l.text(text).starts_with('>'))
                .unwrap_or(rest.len());
            if own > 0 {
                self.blocks
                    .push(Block::lines(BlockKind::Signature, &rest[..own]));
            }
            if own < rest.len() {
                self.blocks
                    .push(Block::lines(BlockKind::Quoted, &rest[own..]));
            }
            return;
        }
        // No closing: a last block such as `Ivan` is still a signature.
        let paragraphs = self
            .blocks
            .iter()
            .filter(|b| b.kind == BlockKind::Paragraph)
            .count();
        if let Some(b) = self.blocks.last_mut()
            && b.kind == BlockKind::Paragraph
            && paragraphs > 1
            && text[b.span.clone()]
                .lines()
                .all(|l| l.split_whitespace().count() <= 4 && !structure::ends_sentence(l.trim()))
        {
            b.kind = BlockKind::Signature;
            b.sentences.clear();
        }
    }

    /// Drops everything from `at` on; a paragraph that goes over `at` is shortened.
    fn cut_from(&mut self, at: usize) {
        self.blocks.retain(|b| b.span.start < at);
        if let Some(b) = self.blocks.last_mut()
            && b.span.end > at
        {
            b.sentences.retain(|s| s.span.end <= at);
            b.span = trim(self.text, b.span.start..at);
        }
    }

    /// The sections under the title. The title's own text introduces the others, so it is
    /// not one of them.
    pub fn sections(&self) -> Vec<Section> {
        let headings: Vec<&Block> = self
            .blocks
            .iter()
            .filter(|b| b.kind == BlockKind::Heading)
            .collect();
        let starts_with_heading =
            matches!(self.blocks.first(), Some(b) if b.kind == BlockKind::Heading);
        let title = match headings.as_slice() {
            [first, second, ..] if starts_with_heading => {
                first.level == 0 || first.level < second.level
            }
            _ => false,
        };
        let ends = headings
            .iter()
            .skip(1)
            .map(|b| self.text[..b.span.start].rfind('\n').unwrap_or_default())
            .chain([self.text.len()]);
        headings
            .iter()
            .zip(ends)
            .skip(usize::from(title))
            .map(|(b, end)| Section {
                heading: b.span.clone(),
                body: b.span.end..end,
            })
            .collect()
    }

    /// Sentences of all checked blocks, with their block.
    pub fn sentences(&self) -> impl Iterator<Item = (&Block, &Sentence)> {
        self.blocks
            .iter()
            .flat_map(|b| b.sentences.iter().map(move |s| (b, s)))
    }

    /// Every heading starts a section, numbered from 1; the text before the first heading is
    /// section 0 when it has words. A heading directly followed by another one belongs to the
    /// next section. Together they cover the whole text (specs/010-long-texts data-model §2).
    pub fn numbered_sections(&self) -> Vec<NumberedSection> {
        let line_start = |at: usize| self.text[..at].rfind('\n').map_or(0, |i| i + 1);
        let headings: Vec<&Block> = self
            .blocks
            .iter()
            .filter(|b| b.kind == BlockKind::Heading)
            .collect();
        let mut out = Vec::new();
        let first = headings
            .first()
            .map_or(self.text.len(), |b| line_start(b.span.start));
        if self.text[..first].chars().any(char::is_alphanumeric) {
            out.push(NumberedSection {
                number: 0,
                heading: 0..0,
                span: 0..first,
            });
        }
        let mut start: Option<usize> = None;
        for (i, b) in headings.iter().enumerate() {
            let begin = *start.get_or_insert(line_start(b.span.start));
            let end = headings
                .get(i + 1)
                .map_or(self.text.len(), |n| line_start(n.span.start));
            if !self.text[b.span.end..end]
                .chars()
                .any(char::is_alphanumeric)
                && i + 1 < headings.len()
            {
                continue;
            }
            out.push(NumberedSection {
                number: out
                    .iter()
                    .filter(|s: &&NumberedSection| s.number > 0)
                    .count()
                    + 1,
                heading: b.span.clone(),
                span: begin..end,
            });
            start = None;
        }
        out
    }

    pub fn stats(&self) -> Stats {
        let (mut sentences, mut words, mut syll) = (0, 0, 0);
        for (_, s) in self.sentences().filter(|(_, s)| !s.is_empty()) {
            sentences += 1;
            words += s.len();
            syll += s.syllables();
        }
        Stats {
            sentences,
            words,
            grade: (grade(sentences, words, syll) * 10.0).round() / 10.0,
            reading_secs: reading_secs(words),
        }
    }
}

/// 200 words per minute, rounded up.
pub(super) fn reading_secs(words: usize) -> u32 {
    (words * 3).div_ceil(10) as u32
}

impl Block {
    fn plain(kind: BlockKind, span: Span) -> Self {
        Self {
            kind,
            span,
            level: 0,
            sentences: Vec::new(),
        }
    }

    fn lines(kind: BlockKind, lines: &[&Line]) -> Self {
        Self::plain(kind, lines[0].span.start..lines[lines.len() - 1].span.end)
    }
}

/// Turns groups of lines into blocks with words.
struct Reader<'a> {
    text: &'a str,
    format: Format,
    lang: Option<&'static Language>,
}

impl<'a> Reader<'a> {
    fn new(text: &'a str, format: Format) -> Self {
        Self {
            text,
            format,
            lang: Languages::builtin().recognise_file(text, format),
        }
    }

    fn block(&self, g: &structure::Group) -> Block {
        let b = structure::block(self.text, g, Languages::builtin(), self.lang, self.format);
        Block {
            kind: match b.kind {
                structure::BlockKind::Paragraph => BlockKind::Paragraph,
                structure::BlockKind::Heading => BlockKind::Heading,
                structure::BlockKind::Item => BlockKind::ListItem,
                structure::BlockKind::Quotation => BlockKind::Quoted,
                structure::BlockKind::Fixed => BlockKind::Code,
            },
            span: b.span,
            level: b.level,
            // Quotations are someone else's words: not checked.
            sentences: match b.kind {
                structure::BlockKind::Quotation => Vec::new(),
                _ => b
                    .sentences
                    .into_iter()
                    .filter_map(|span| {
                        let words = words(self.text, span.clone(), self.format);
                        (!words.is_empty()).then_some(Sentence { span, words })
                    })
                    .collect(),
            },
        }
    }
}

/// `Hi Anna,` `Dear colleagues,` `Mark,`
fn is_greeting(line: &str) -> bool {
    let n = line.split_whitespace().count();
    let lower = line.to_lowercase();
    let word = en::rules().greetings.iter().any(|g| {
        lower
            .strip_prefix(g.as_str())
            .is_some_and(|r| !r.starts_with(char::is_alphanumeric))
    });
    (word && n <= 7 && !line.ends_with(['.', '?']))
        || (n <= 3 && line.ends_with(',') && line.starts_with(char::is_uppercase))
}

/// `Best regards,` `Thanks a lot, they looked great!`
fn is_closing(line: &str) -> bool {
    let lower = line.to_lowercase();
    line.split_whitespace().count() <= 7
        && !line.ends_with(['.', '?', ':'])
        && en::rules().closings.iter().any(|c| {
            lower
                .strip_prefix(c.as_str())
                .is_some_and(|r| !r.starts_with(char::is_alphanumeric))
        })
}

fn is_apostrophe(c: char) -> bool {
    matches!(c, '\'' | '’')
}

/// Lowercase with straight apostrophes.
pub fn fold(s: &str) -> String {
    s.to_lowercase().replace('’', "'")
}

fn is_opaque(chunk: &str) -> bool {
    let c = chunk.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '>', '"', '\'', '”']);
    let dotted_name = || {
        // example.org, config.toml; not "e.g", "U.S" or "3.5".
        let parts: Vec<&str> = c.split('.').collect();
        parts.len() > 1
            && parts.iter().all(|p| !p.is_empty())
            && parts.iter().any(|p| p.chars().count() > 1)
            && c.chars().any(char::is_alphabetic)
            && parts.iter().all(|p| {
                p.chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '-' | '/' | '_'))
            })
    };
    c.contains("://")
        || c.contains('\\')
        || c.contains('_') && !c.trim_matches('_').is_empty() && c.trim_matches('_').contains('_')
        || c.strip_prefix(['/', '~']).is_some_and(|r| r.len() > 1)
        || c.starts_with("./")
        || c.starts_with("www.")
        || c.contains('@')
        || c.matches('/').count() > 1 && c.contains(char::is_alphabetic)
        || c.starts_with("--") && c.len() > 2 && !c[2..].starts_with('-')
        || dotted_name()
}

/// Words of a sentence; links, addresses, paths and inline code are one opaque word each.
fn words(text: &str, span: Span, format: Format) -> Vec<Word> {
    let s = &text[span.clone()];
    let mut out = Vec::new();
    let mut push = |range: Span, kind: WordKind| {
        out.push(Word {
            lower: fold(&s[range.clone()]),
            span: span.start + range.start..span.start + range.end,
            kind,
        });
    };
    let mut at = 0;
    while at < s.len() {
        let rest = &s[at..];
        let c = rest.chars().next().expect("not at the end");
        if format == Format::Org {
            if let Some(len) = org_opaque(s, at) {
                push(at..at + len, WordKind::Opaque);
                at += len;
                continue;
            }
            // `/emphasis/` is not a path.
            if c == '/' && sentences::org_marked(s, at, &['/']).is_some() {
                at += 1;
                continue;
            }
        }
        // Inline code, and the address of a Markdown link.
        let closing = match c {
            '`' => Some('`'),
            '(' if s[..at].ends_with(']') => Some(')'),
            '<' if rest[1..].starts_with("http") => Some('>'),
            _ => None,
        };
        if let Some(q) = closing
            && let Some(n) = rest[1..].find(q)
        {
            push(at..at + n + 2, WordKind::Opaque);
            at += n + 2;
            continue;
        }
        let starts_chunk = s[..at]
            .chars()
            .next_back()
            .is_none_or(|p| p.is_whitespace() || matches!(p, '(' | '[' | '"' | '“' | '\'' | '<'));
        if starts_chunk && !c.is_whitespace() {
            let len = rest.find(char::is_whitespace).unwrap_or(rest.len());
            // A Markdown link is text and address, not one chunk.
            if !rest[..len].contains("](") && is_opaque(&rest[..len]) {
                let chunk = rest[..len].trim_end_matches([
                    '.', ',', ';', ':', '!', '?', ')', ']', '>', '"', '\'', '”',
                ]);
                push(at..at + chunk.len(), WordKind::Opaque);
                at += chunk.len();
                continue;
            }
        }
        if !c.is_alphanumeric() {
            at += c.len_utf8();
            continue;
        }
        let len = word_len(rest);
        let kind = if rest[..len].contains(|c: char| c.is_ascii_digit()) {
            WordKind::Number
        } else {
            WordKind::Word
        };
        push(at..at + len, kind);
        at += len;
    }
    out
}

/// Length of the part of Org text at `at` that is not words: `=verbatim=`, `~code~`, and
/// the address of `[[address][words]]`.
fn org_opaque(s: &str, at: usize) -> Option<usize> {
    if let Some(end) = sentences::org_verbatim(s, at) {
        return Some(end - at);
    }
    let link = s[at..].strip_prefix("[[")?;
    Some(2 + link.find(']')? + 1)
}

/// Length of the word at the start of `s`: letters and digits with inner apostrophes and
/// hyphens, separators inside figures and dates, periods inside `e.g` and `U.S`.
fn word_len(s: &str) -> usize {
    let mut end = 0;
    let mut it = s.char_indices().peekable();
    let mut prev = ' ';
    while let Some((i, c)) = it.next() {
        let next = it.peek().map(|&(_, n)| n);
        let inner = match c {
            c if c.is_alphanumeric() => true,
            // Combining marks belong to the letter before them.
            '\u{300}'..='\u{36f}' => true,
            '-' => next.is_some_and(char::is_alphanumeric),
            c if is_apostrophe(c) => next.is_some_and(char::is_alphanumeric),
            '.' | ',' | ':' | '/' => {
                prev.is_ascii_digit() && next.is_some_and(|n| n.is_ascii_digit())
                    || c == '.' && prev.is_alphabetic() && next.is_some_and(char::is_alphabetic)
            }
            _ => false,
        };
        if !inner {
            break;
        }
        end = i + c.len_utf8();
        prev = c;
    }
    end
}

/// Syllables by vowel groups, with the usual corrections for a silent e.
pub fn syllables(word: &str) -> usize {
    let w: Vec<char> = word
        .chars()
        .filter(|c| c.is_alphabetic())
        .flat_map(char::to_lowercase)
        .collect();
    let vowel = |c: char| {
        matches!(
            c,
            'a' | 'e' | 'i' | 'o' | 'u' | 'y' | 'é' | 'è' | 'ö' | 'ü' | 'ä'
        )
    };
    let groups = w
        .iter()
        .enumerate()
        .filter(|&(i, &c)| vowel(c) && (i == 0 || !vowel(w[i - 1])))
        .count();
    let n = w.len();
    let ends = |s: &str| n > s.len() && w[n - s.len()..].iter().copied().eq(s.chars());
    let before = |back: usize| n > back && vowel(w[n - back - 1]);
    let silent = if ends("e") {
        // "make", but "table" and "the"
        !(before(1) || ends("le") && !before(2))
    } else if ends("ed") {
        // "moved", but "needed"
        !(before(2) || ends("ted") || ends("ded"))
    } else if ends("es") {
        // "makes", but "boxes"
        !(before(2)
            || ["ses", "zes", "xes", "ches", "shes", "ces", "ges"]
                .iter()
                .any(|e| ends(e))
            || ends("les") && n > 3 && !before(3))
    } else {
        false
    };
    groups.saturating_sub(usize::from(silent)).max(1)
}

/// Flesch–Kincaid grade, not below 0.
fn grade(sentences: usize, words: usize, syllables: usize) -> f32 {
    if sentences == 0 || words == 0 {
        return 0.0;
    }
    let (s, w, y) = (sentences as f32, words as f32, syllables as f32);
    (0.39 * w / s + 11.8 * y / w - 15.59).max(0.0)
}

/// Byte positions to character positions.
pub struct CharMap {
    /// Byte start of every character, then the length.
    starts: Vec<usize>,
}

impl CharMap {
    pub fn new(text: &str) -> Self {
        Self {
            starts: text
                .char_indices()
                .map(|(i, _)| i)
                .chain([text.len()])
                .collect(),
        }
    }

    pub fn char_at(&self, byte: usize) -> usize {
        self.starts.partition_point(|&b| b < byte)
    }

    /// Byte position of character `n` (the end of the text when there are fewer).
    pub fn byte_at(&self, n: usize) -> usize {
        self.starts[n.min(self.starts.len() - 1)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(text: &str, email: bool) -> Vec<(BlockKind, &str)> {
        Document::parse(text, email)
            .blocks
            .iter()
            .map(|b| (b.kind, &text[b.span.clone()]))
            .collect()
    }

    fn sents(text: &str) -> Vec<&str> {
        Document::parse(text, false)
            .sentences()
            .map(|(_, s)| &text[s.span.clone()])
            .collect()
    }

    fn tokens(text: &str) -> Vec<(&str, WordKind)> {
        Document::parse(text, false)
            .sentences()
            .flat_map(|(_, s)| s.words.clone())
            .map(|w| (&text[w.span], w.kind))
            .collect()
    }

    #[test]
    fn numbered_sections_cover_the_whole_text() {
        let of = |text: &str| -> Vec<(usize, String, String)> {
            let doc = Document::parse(text, false);
            let s = doc.numbered_sections();
            // No gaps, no overlap.
            assert_eq!(s.first().map(|x| x.span.start), Some(0));
            assert_eq!(s.last().map(|x| x.span.end), Some(text.len()));
            for w in s.windows(2) {
                assert_eq!(w[0].span.end, w[1].span.start);
            }
            s.iter()
                .map(|x| {
                    (
                        x.number,
                        text[x.heading.clone()].to_owned(),
                        text[x.span.clone()].trim().replace('\n', "|"),
                    )
                })
                .collect()
        };
        let t = "Some intro words.\n\n# Report\n\nGoal here.\n\n## Costs\n\n### Detail\n\nIt cost 5 euros.\n";
        assert_eq!(
            of(t),
            [
                (0, String::new(), "Some intro words.".into()),
                (1, "Report".into(), "# Report||Goal here.".into()),
                (
                    2,
                    "Detail".into(),
                    "## Costs||### Detail||It cost 5 euros.".into()
                ),
            ]
        );
        // Without words before the first heading there is no section 0.
        let t = "# Title\n\nText.\n\n## Two\n\nMore.";
        assert_eq!(of(t).iter().map(|s| s.0).collect::<Vec<_>>(), [1, 2]);
        // No heading at all: one section 0.
        assert_eq!(of("Just text.\n\nMore text.").len(), 1);
    }

    #[test]
    fn sections_leave_out_the_title() {
        let of = |text: &str| -> Vec<String> {
            let doc = Document::parse(text, false);
            let s = doc.sections();
            s.iter()
                .map(|s| {
                    let body = text[s.body.clone()].trim().replace('\n', " ");
                    format!("{}: {body}", &text[s.heading.clone()])
                })
                .collect()
        };
        let md = "# Title\n\nIntro.\n\n## One\n\nA b.\n\nC d.\n\n## Two\n\nE f.";
        assert_eq!(of(md), ["One: A b.  C d.", "Two: E f."]);
        // Headings of the same level: no title.
        assert_eq!(of("# One\n\nA b.\n\n# Two\n\nE f.").len(), 2);
        assert_eq!(
            of("Intro text.\n\n## One\n\nA b.\n\n### Two\n\nE f.").len(),
            2
        );
        let plain = "Title\n\nIntro.\n\nOne\n\nA b.\n\nTwo\n\nE f.";
        assert_eq!(of(plain), ["One: A b.", "Two: E f."]);
        assert!(of("Only text. No heading.").is_empty());
    }

    #[test]
    fn email_blocks() {
        use BlockKind::*;
        let t = "Subject: Figures\n\nHi Anna,\n\nPlease call me.\n\n- one\n- two\n\nBest regards,\nTom Hill\nNorda\n\n> old mail\n> more";
        assert_eq!(
            kinds(t, true),
            [
                (Subject, "Figures"),
                (Greeting, "Hi Anna,"),
                (Paragraph, "Please call me."),
                (ListItem, "one"),
                (ListItem, "two"),
                (Closing, "Best regards,"),
                (Signature, "Tom Hill\nNorda"),
                (Quoted, "> old mail\n> more"),
            ]
        );
    }

    #[test]
    fn greeting_and_body_in_one_paragraph_and_no_closing() {
        use BlockKind::*;
        assert_eq!(
            kinds("Mark,\nI need the figures.\n\nIvan", true),
            [
                (Greeting, "Mark,"),
                (Paragraph, "I need the figures."),
                (Signature, "Ivan"),
            ]
        );
        let t = "Hi Mia,\n\nCan you help?\n\nThanks a lot, they looked great!\nBen";
        assert_eq!(kinds(t, true)[2].0, Closing);
        // One paragraph is a text, not a signature.
        assert_eq!(kinds("Call me", true), [(Paragraph, "Call me")]);
    }

    #[test]
    fn document_blocks() {
        use BlockKind::*;
        let t = "# Costs\n\nPrinter costs in 2025\n\nThe text.\n\n```\nlet x = 1;\n\nlet y;\n```\n\n| a | b |\n|---|---|\n\n1. First\n   goes on\n2) Second";
        assert_eq!(
            kinds(t, false),
            [
                (Heading, "Costs"),
                (Heading, "Printer costs in 2025"),
                (Paragraph, "The text."),
                (Code, "```\nlet x = 1;\n\nlet y;\n```"),
                (Code, "| a | b |\n|---|---|"),
                (ListItem, "First\n   goes on"),
                (ListItem, "Second"),
            ]
        );
        // An open fence goes to the end of the text.
        assert_eq!(kinds("```\ncode", false), [(Code, "```\ncode")]);
        // A single line is the text to check.
        assert_eq!(kinds("we will go", false), [(Paragraph, "we will go")]);
    }

    #[test]
    fn periods_that_do_not_end_a_sentence() {
        for one in [
            "We use tools, e.g. editors, i.e. Programs.",
            "Dr. Smith and J. Smith met Ms. Berg.",
            "It costs 3.5 euros at 10.30 today.",
            "See example.org/a.b for more.",
            "He asked \"Is it ready?\" and left.",
            "Well... maybe later.",
            "Bring pens, paper, etc. to the room.",
            "Use `a. B` here.",
        ] {
            assert_eq!(sents(one), [one]);
        }
        assert_eq!(
            sents("It is 3.5. We left. then we ran! Ok?"),
            ["It is 3.5.", "We left.", "then we ran!", "Ok?"]
        );
        assert_eq!(sents("Pens, etc. We left."), ["Pens, etc.", "We left."]);
        assert_eq!(sents("It is you and I. We left.").len(), 2);
        assert_eq!(sents("He said “Go.” We left.").len(), 2);
        assert_eq!(sents("Meet in building B. The room is open.").len(), 2);
    }

    #[test]
    fn short_lines_are_not_joined_but_wrapped_lines_are() {
        assert_eq!(
            sents("Norda Ltd\nMain Street 5\nHamburg"),
            ["Norda Ltd", "Main Street 5", "Hamburg"]
        );
        let wrapped = "We are close to finishing the new safety manual for the\nworkshop and Anna will read it.";
        assert_eq!(sents(wrapped), [wrapped]);
        assert_eq!(
            sents("We will go\nto the office."),
            ["We will go\nto the office."]
        );
    }

    #[test]
    fn words_and_opaque_parts() {
        use WordKind::*;
        assert_eq!(
            tokens("Don’t e-mail olga@example.org, see https://a.b/c?d=1 or /etc/hosts."),
            [
                ("Don’t", Word),
                ("e-mail", Word),
                ("olga@example.org", Opaque),
                ("see", Word),
                ("https://a.b/c?d=1", Opaque),
                ("or", Word),
                ("/etc/hosts", Opaque),
            ]
        );
        assert_eq!(
            tokens(
                "On 2026-05-14 and 12/05/2026, 1,200.50 and/or Q3 (e.g. `x y`) [the guide](a/b.md)."
            ),
            [
                ("On", Word),
                ("2026-05-14", Number),
                ("and", Word),
                ("12/05/2026", Number),
                ("1,200.50", Number),
                ("and", Word),
                ("or", Word),
                ("Q3", Number),
                ("e.g", Word),
                ("`x y`", Opaque),
                ("the", Word),
                ("guide", Word),
                ("(a/b.md)", Opaque),
            ]
        );
        let t = "See a@b.c now.";
        let d = Document::parse(t, false);
        assert_eq!(d.sentences().next().unwrap().1.len(), 2);
        assert_eq!(d.stats().words, 2);
    }

    #[test]
    fn skipped_blocks_are_not_counted() {
        let t = "Subject: A long subject\n\nHi Anna,\n\nWe left.\n\nBest regards,\nTom\n\n> We came here before.";
        let s = Document::parse(t, true).stats();
        assert_eq!((s.sentences, s.words), (1, 2));
    }

    #[test]
    fn positions_survive_crlf_emoji_and_typographic_quotes() {
        let t = "Hi 👋 Anna,\r\n\r\nWe “can’t” go 🎉.\r\nBring naïve résumés.\r\n";
        let map = CharMap::new(t);
        let chars: Vec<char> = t.chars().collect();
        let d = Document::parse(t, false);
        let mut n = 0;
        for (_, s) in d.sentences() {
            for span in s.words.iter().map(|w| &w.span).chain([&s.span]) {
                let (a, b) = (map.char_at(span.start), map.char_at(span.end));
                let by_chars: String = chars[a..b].iter().collect();
                assert_eq!(by_chars, t[span.clone()]);
                assert_eq!((map.byte_at(a), map.byte_at(b)), (span.start, span.end));
                n += 1;
            }
        }
        assert!(n > 8);
    }

    #[test]
    fn syllable_counts() {
        for (w, n) in [
            ("the", 1),
            ("make", 1),
            ("table", 2),
            ("moved", 1),
            ("needed", 2),
            ("makes", 1),
            ("boxes", 2),
            ("people", 2),
            ("utilize", 3),
            ("information", 4),
            ("q3", 1),
        ] {
            assert_eq!(syllables(w), n, "{w}");
        }
    }

    #[test]
    fn grade_is_low_for_simple_and_high_for_heavy_text() {
        let g = |t| Document::parse(t, false).stats().grade;
        assert!(g("We went home. It was late.") < 3.0);
        assert!(
            g(
                "The implementation of the utilization of the organizational documentation infrastructure necessitates considerable deliberation."
            ) > 15.0
        );
        assert_eq!(g("> only a quote"), 0.0);
    }
}
