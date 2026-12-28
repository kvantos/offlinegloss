//! Sentences and paragraphs of any text, without a model (specs/011-text-structure). Nothing
//! here knows the writing check or a model; what depends on a language is in [`lang`], and
//! what depends on a kind of file in [`format`].

pub mod breaks;
pub mod format;
pub mod lang;
pub mod paragraphs;
pub mod repair;
pub mod sentences;

use std::ops::Range;

use crate::{CoreError, Result};

pub use breaks::{Break, Limit};
pub use format::{Format, Line, Role};
pub use lang::{Language, Languages};
pub use paragraphs::{Paragraph, ParagraphChoice, ParagraphKind};

pub type Span = Range<usize>;

/// Longest text, in characters (FR-013).
pub const MAX_CHARS: usize = 100_000;

/// A single line of up to this many words that does not end like a sentence is a heading.
const HEADING_WORDS: usize = 12;

/// How a text is read: what paragraphs and breaks need to know besides the text.
#[derive(Debug, Clone, Copy)]
pub struct Reading<'a> {
    pub languages: &'a Languages,
    /// The language most of the text is in.
    pub whole: Option<&'a Language>,
    pub format: Format,
    /// How long its assumed paragraphs may be; not a setting, so that numbers are the same
    /// everywhere.
    pub limit: Limit,
}

pub(crate) fn trim(text: &str, span: Span) -> Span {
    let s = &text[span.clone()];
    let start = span.start + (s.len() - s.trim_start().len());
    let end = span.end - (s.len() - s.trim_end().len());
    start.min(end)..end
}

/// Refuses an empty text and one that is too long.
pub fn validate(text: &str) -> Result<()> {
    if text.trim().is_empty() {
        return Err(CoreError::InvalidInput("the text is empty".into()));
    }
    let chars = text.chars().count();
    if chars > MAX_CHARS {
        return Err(CoreError::InvalidInput(format!(
            "the text has {chars} characters; at most {MAX_CHARS} can be checked"
        )));
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockKind {
    Paragraph,
    Heading,
    /// One item of a list.
    Item,
    Quotation,
    /// Code, tables, properties, comments.
    Fixed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub kind: BlockKind,
    /// Without the marks of a heading or a list item.
    pub span: Span,
    /// Marks of a heading; 0 for a short line of its own and for other blocks.
    pub level: usize,
    /// Of paragraphs, items, headings and quotations.
    pub sentences: Vec<Span>,
}

/// Lines that belong together, before anything is known about sentences.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub kind: BlockKind,
    pub level: usize,
    /// The words of every line.
    pub lines: Vec<Span>,
}

impl Group {
    pub fn span(&self) -> Span {
        self.lines[0].start..self.lines[self.lines.len() - 1].end
    }
}

/// Divides the lines into groups: at blank lines, and where the role changes.
pub fn groups(lines: &[Line]) -> Vec<Group> {
    let mut out: Vec<Group> = Vec::new();
    // Whether the next line may go on with the last group.
    let mut open = false;
    for l in lines {
        let (kind, level, words) = match &l.role {
            // Blank lines inside a fence or a source block have the role `Fixed`.
            Role::Blank => {
                open = false;
                continue;
            }
            Role::Heading { level, words } => (BlockKind::Heading, *level, words.clone()),
            Role::Item { words } => (BlockKind::Item, 0, words.clone()),
            Role::Quote => (BlockKind::Quotation, 0, l.span.clone()),
            Role::Fixed => (BlockKind::Fixed, 0, l.span.clone()),
            Role::Text => (BlockKind::Paragraph, 0, l.span.clone()),
        };
        if open
            && !l.starts
            && let Some(g) = out.last_mut()
        {
            let same = match (g.kind, kind) {
                (BlockKind::Heading, _) => false,
                (_, BlockKind::Heading | BlockKind::Item) => false,
                // Indented lines go on with the item.
                (BlockKind::Item, BlockKind::Paragraph) => l.indent > 0,
                (a, b) => a == b,
            };
            if same {
                g.lines.push(words);
                continue;
            }
        }
        out.push(Group {
            kind,
            level,
            lines: vec![words],
        });
        open = true;
    }
    out
}

/// Whether `s` ends like a sentence, a list of things or a quotation.
pub fn ends_sentence(s: &str) -> bool {
    s.trim_end_matches(['"', '\'', '”', '’', ')', ']', '*', '_'])
        .ends_with(['.', '!', '?', '…', ':', ';', '。', '！', '？', '：', '；'])
}

/// Whether a group is one short line without an end mark, which people use as a heading.
/// Formats with marks for headings only do not have it.
pub fn is_short_line(text: &str, g: &Group, format: Format) -> bool {
    g.kind == BlockKind::Paragraph
        && g.lines.len() == 1
        && reads_as_heading(&text[g.span()], format)
}

/// Whether `s` would be a heading on a line of its own.
fn reads_as_heading(s: &str, format: Format) -> bool {
    format != Format::Org
        && !s.contains('\n')
        && !ends_sentence(s)
        && lang::rough_words(s) <= HEADING_WORDS
}

/// The block of one group, with its sentences by the rules of its own language.
pub fn block(
    text: &str,
    g: &Group,
    languages: &Languages,
    whole: Option<&Language>,
    format: Format,
) -> Block {
    let span = g.span();
    let lang = languages
        .of_paragraph(&text[span.clone()], whole)
        .or(whole)
        .or_else(|| languages.iter().next());
    let sentences = match (g.kind, lang) {
        (BlockKind::Fixed, _) | (_, None) => Vec::new(),
        (kind, Some(lang)) => {
            let pieces = match kind {
                BlockKind::Paragraph | BlockKind::Quotation => join_wrapped(text, &g.lines, lang),
                _ => g.lines.clone(),
            };
            pieces
                .into_iter()
                .flat_map(|p| sentences::split(text, p, lang, format))
                .collect()
        }
    };
    Block {
        kind: g.kind,
        span,
        level: g.level,
        sentences,
    }
}

/// Joins lines that were wrapped at a margin; short lines stay pieces of their own, so an
/// address does not become one long sentence.
fn join_wrapped(text: &str, lines: &[Span], lang: &Language) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::new();
    let mut before = 0;
    for l in lines {
        let s = &text[l.clone()];
        let wrapped = before >= lang.wrapped_line || s.starts_with(char::is_lowercase);
        match out.last_mut() {
            Some(p) if wrapped => p.end = l.end,
            _ => out.push(l.clone()),
        }
        before = s.chars().count();
    }
    out
}

/// A divided text.
#[derive(Debug, Clone)]
pub struct Structure<'a> {
    pub text: &'a str,
    pub blocks: Vec<Block>,
    pub paragraphs: Vec<Paragraph>,
    /// The language most of it is in; `None`: not supported.
    pub lang: Option<&'static str>,
}

impl<'a> Structure<'a> {
    pub fn of(text: &'a str, format: Format, languages: &Languages) -> Self {
        let whole = languages.recognise_file(text, format);
        let groups = groups(&format::lines(text, format));
        let alone = groups.len() == 1;
        let blocks: Vec<Block> = groups
            .iter()
            .map(|g| {
                let mut b = block(text, g, languages, whole, format);
                if !alone && is_short_line(text, g, format) {
                    b.kind = BlockKind::Heading;
                }
                b
            })
            .collect();
        Self {
            paragraphs: paragraphs::number(
                text,
                &blocks,
                &Reading {
                    languages,
                    whole,
                    format,
                    limit: Limit::OTHER,
                },
            ),
            lang: whole.map(|l| l.code),
            text,
            blocks,
        }
    }
}
