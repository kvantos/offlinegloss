//! Paragraphs with their numbers, for people: in the list of the structure, in findings and
//! where a paragraph is chosen (specs/011-text-structure data-model §4).

use std::collections::BTreeSet;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::lang::Language;
use super::{Block, BlockKind, Reading, Span, breaks, trim};
use crate::{CoreError, Result};

/// `first_words` has this many words, or characters where words are not divided by spaces.
const FIRST_WORDS: usize = 8;
const FIRST_CHARS: usize = 16;
/// Characters of [`Paragraph::beginning`].
const BEGINNING_CHARS: usize = 28;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ParagraphKind {
    Paragraph,
    /// A whole list.
    List,
    Quotation,
}

/// One logical block; positions are bytes of the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paragraph {
    /// From 1, in text order.
    pub number: usize,
    pub kind: ParagraphKind,
    pub span: Span,
    /// The sentences, or the items of a list.
    pub sentences: usize,
    pub first_words: String,
    /// Whether more words follow them.
    pub more: bool,
    /// The nearest heading above, with words.
    pub heading: Option<String>,
    /// The code of its language; `None`: not supported.
    pub lang: Option<&'static str>,
    /// The border was not in the text.
    pub assumed: bool,
}

impl Paragraph {
    /// [`Self::first_words`] short enough for a line: `The busiest month …`.
    pub fn beginning(&self) -> String {
        let mut out = String::new();
        for w in self.first_words.split(' ') {
            if !out.is_empty() && out.chars().count() + w.chars().count() > BEGINNING_CHARS {
                break;
            }
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(w);
        }
        let more = self.more || out.len() < self.first_words.len();
        out + if more { " …" } else { "" }
    }
}

fn has_words(s: &str) -> bool {
    s.contains(char::is_alphanumeric)
}

/// Numbers the paragraphs, lists and quotations among `blocks`. Headings, fixed blocks and
/// blocks without a word get no number. A solid block is several paragraphs, which are only
/// assumed: they begin where [`breaks`] proposes it.
pub fn number(text: &str, blocks: &[Block], r: &Reading) -> Vec<Paragraph> {
    let Reading {
        languages, whole, ..
    } = *r;
    let mut out: Vec<Paragraph> = Vec::new();
    let mut heading: Option<String> = None;
    // The list the block before this one belongs to.
    let mut in_list = false;
    for b in blocks {
        let was_list = std::mem::replace(&mut in_list, b.kind == BlockKind::Item);
        let s = &text[b.span.clone()];
        let kind = match b.kind {
            BlockKind::Heading => {
                if has_words(s) {
                    heading = Some(one_line(s));
                }
                continue;
            }
            BlockKind::Fixed => continue,
            BlockKind::Item
                if was_list && out.last().is_some_and(|p| p.kind == ParagraphKind::List) =>
            {
                let p = out.last_mut().expect("just looked at");
                p.span.end = b.span.end;
                p.sentences += 1;
                p.more = true;
                continue;
            }
            BlockKind::Item => ParagraphKind::List,
            BlockKind::Paragraph => ParagraphKind::Paragraph,
            BlockKind::Quotation => ParagraphKind::Quotation,
        };
        if !has_words(s) {
            continue;
        }
        let lang = languages.of_paragraph(s, whole);
        let starts = breaks::starts(text, b, lang, r);
        let assumed = !starts.is_empty();
        let mut start = b.span.start;
        for next in starts.into_iter().map(|s| s.start).chain([b.span.end]) {
            let span = trim(text, start..next);
            let (first_words, more) = first_words(&text[span.clone()], kind, lang.or(whole));
            let sentences = b
                .sentences
                .iter()
                .filter(|s| span.start <= s.start && s.end <= span.end)
                .filter(|s| has_words(&text[(*s).clone()]))
                .count();
            out.push(Paragraph {
                number: out.len() + 1,
                kind,
                sentences: if kind == ParagraphKind::List {
                    1
                } else {
                    sentences
                },
                first_words,
                more,
                heading: heading.clone(),
                lang: lang.map(|l| l.code),
                assumed,
                span,
            });
            start = next;
        }
    }
    out
}

fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The first words, and whether more follow.
fn first_words(s: &str, kind: ParagraphKind, lang: Option<&Language>) -> (String, bool) {
    let mut words = s
        .split_whitespace()
        // The marks of a quotation are not its words.
        .filter(|w| kind != ParagraphKind::Quotation || !w.chars().all(|c| c == '>'))
        .map(|w| match kind {
            ParagraphKind::Quotation => w.trim_start_matches('>'),
            _ => w,
        });
    if lang.is_some_and(|l| !l.space_between_sentences) {
        let line = words.collect::<Vec<_>>().join(" ");
        let more = line.chars().count() > FIRST_CHARS;
        return (line.chars().take(FIRST_CHARS).collect(), more);
    }
    let first: Vec<&str> = words.by_ref().take(FIRST_WORDS).collect();
    (first.join(" "), words.next().is_some())
}

// ------------------------------------------------------------------ choosing

/// `7` or `3-5` (`--paragraph`, API `paragraphs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParagraphChoice {
    pub first: usize,
    pub last: usize,
}

impl FromStr for ParagraphChoice {
    type Err = String;

    fn from_str(s: &str) -> std::result::Result<Self, String> {
        let wrong = || format!("'{s}' is not a paragraph number or a range such as 3-5");
        let number = |s: &str| s.trim().parse::<usize>().map_err(|_| wrong());
        let (first, last) = match s.split_once(['-', '–']) {
            Some((a, b)) => (number(a)?, number(b)?),
            None => (number(s)?, number(s)?),
        };
        if first > last {
            return Err(format!("the range '{s}' is empty"));
        }
        Ok(Self { first, last })
    }
}

impl std::fmt::Display for ParagraphChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.first == self.last {
            write!(f, "{}", self.first)
        } else {
            write!(f, "{}-{}", self.first, self.last)
        }
    }
}

impl Serialize for ParagraphChoice {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        if self.first == self.last {
            s.serialize_u64(self.first as u64)
        } else {
            s.collect_str(self)
        }
    }
}

impl<'de> Deserialize<'de> for ParagraphChoice {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Wire {
            Number(usize),
            Range(String),
        }
        match Wire::deserialize(d)? {
            Wire::Number(n) => Ok(Self { first: n, last: n }),
            Wire::Range(s) => s.parse().map_err(serde::de::Error::custom),
        }
    }
}

/// The chosen paragraphs in text order, each once. A number that does not exist is an error
/// (data-model §8).
pub fn choose<'a>(all: &'a [Paragraph], choices: &[ParagraphChoice]) -> Result<Vec<&'a Paragraph>> {
    let mut numbers = BTreeSet::new();
    for c in choices {
        for n in [c.first, c.last] {
            if n == 0 || n > all.len() {
                return Err(CoreError::InvalidInput(format!(
                    "there is no paragraph {n}; the text has {}",
                    all.len()
                )));
            }
        }
        if c.first > c.last {
            return Err(CoreError::InvalidInput(format!("the range '{c}' is empty")));
        }
        numbers.extend(c.first..=c.last);
    }
    Ok(numbers.into_iter().map(|n| &all[n - 1]).collect())
}
