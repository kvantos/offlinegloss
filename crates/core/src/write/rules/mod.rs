//! The fixed rules (FR-008, FR-009): functions over the [`Document`] that return findings.

mod consistency;
mod lists;
pub mod paragraphs;
mod passive;
mod sentences;
pub mod spelling;
mod structure;
mod words;

use super::en::LanguageRules;
use super::text::{CharMap, Document, Sentence, Span, Word, WordKind};
use super::{Category, Finding, Limits, Origin, ParagraphBreak, Place, Priority, Profile, Skipped};
use crate::Result;
use crate::structure::breaks::Proposal;
use spelling::Speller;

/// What every rule gets.
pub struct Context<'a> {
    pub doc: &'a Document<'a>,
    pub profile: Profile,
    pub limits: Limits,
    pub lang: &'static LanguageRules,
}

impl Context<'_> {
    fn email(&self) -> bool {
        self.profile == Profile::Email
    }

    fn sentences(&self) -> impl Iterator<Item = &Sentence> {
        self.doc.sentences().map(|(_, s)| s)
    }
}

/// A finding with byte positions, before numbering.
#[derive(Debug, Clone)]
pub struct Raw {
    pub category: Category,
    pub rule: &'static str,
    pub priority: Priority,
    /// Empty: the whole text.
    pub places: Vec<Span>,
    pub reason: String,
    pub suggestions: Vec<String>,
    /// Places for new paragraphs, the best one first.
    pub breaks: Vec<Proposal>,
}

impl Raw {
    fn new(category: Category, rule: &'static str, places: Vec<Span>, reason: String) -> Self {
        Self {
            category,
            rule,
            priority: match category {
                Category::Spelling => Priority::High,
                _ => Priority::Normal,
            },
            places,
            reason,
            suggestions: Vec::new(),
            breaks: Vec::new(),
        }
    }

    /// The name that switches it on and off.
    pub fn check(&self) -> Category {
        if self.rule == paragraphs::RULE {
            Category::LongParagraph
        } else {
            self.category
        }
    }

    fn suggest(mut self, s: impl IntoIterator<Item = String>) -> Self {
        self.suggestions = s.into_iter().take(3).collect();
        self
    }

    /// The finding with character positions.
    pub fn finding(self, id: String, origin: Origin, text: &str, map: &CharMap) -> Finding {
        Finding {
            id,
            category: self.category,
            rule: self.rule.to_owned(),
            origin,
            priority: self.priority,
            places: self
                .places
                .iter()
                .map(|s| Place {
                    start: map.char_at(s.start),
                    end: map.char_at(s.end),
                    quote: text[s.clone()].to_owned(),
                })
                .collect(),
            reason: self.reason,
            suggestions: self.suggestions,
            breaks: self
                .breaks
                .into_iter()
                .map(|b| ParagraphBreak {
                    at: map.char_at(b.at),
                    quote: b.quote,
                    reason: b.reason,
                })
                .collect(),
            section: None,
            paragraph: None,
            heading: None,
            hidden: false,
        }
    }
}

/// Runs every rule; the second value lists checks that could not run.
pub fn run(cx: &Context, speller: &Speller) -> Result<(Vec<Raw>, Vec<Skipped>)> {
    let mut out = Vec::new();
    sentences::check(cx, &mut out);
    paragraphs::check(cx, &mut out);
    words::check(cx, &mut out);
    passive::check(cx, &mut out);
    consistency::check(cx, &mut out);
    lists::check(cx, &mut out);
    if cx.email() {
        structure::check(cx, &mut out);
    }
    let skipped = spelling::check(cx, speller, &mut out)?;
    Ok((out, skipped.into_iter().collect()))
}

/// Keeps the stronger of overlapping findings of the same kind (FR-012): `hard_to_read`
/// over `long_sentence` on one sentence; among word findings the longest, then the first in
/// the order of the categories.
pub fn resolve_overlaps(found: &mut Vec<Raw>) {
    let hard: Vec<Span> = found
        .iter()
        .filter(|f| f.category == Category::HardToRead)
        .flat_map(|f| f.places.clone())
        .collect();
    found.retain(|f| f.rule != "long_sentence" || !hard.contains(&f.places[0]));

    let is_word = |c: Category| {
        matches!(
            c,
            Category::SimplerWord
                | Category::Filler
                | Category::Passive
                | Category::Harsh
                | Category::Vague
                | Category::Redundant
        )
    };
    let mut best: Vec<(Span, Category)> = found
        .iter()
        .filter(|f| is_word(f.category) && f.places.len() == 1)
        .map(|f| (f.places[0].clone(), f.category))
        .collect();
    best.sort_by_key(|(s, c)| (std::cmp::Reverse(s.len()), *c, s.start));
    let mut kept: Vec<(Span, Category)> = Vec::new();
    for (s, c) in best {
        if !kept.iter().any(|(k, _)| k.start < s.end && s.start < k.end) {
            kept.push((s, c));
        }
    }
    found.retain(|f| {
        !is_word(f.category)
            || f.places.len() != 1
            || kept.contains(&(f.places[0].clone(), f.category))
    });
}

/// By place; findings about the whole text last.
pub fn sort(found: &mut [Raw]) {
    found.sort_by_key(|f| match f.places.first() {
        Some(p) => (false, p.start, std::cmp::Reverse(p.end), f.category),
        None => (true, 0, std::cmp::Reverse(0), f.category),
    });
}

/// Places in a sentence where the words of `phrase` follow each other without punctuation
/// other than spaces between them.
fn find_phrase(text: &str, s: &Sentence, phrase: &str) -> Vec<Span> {
    let want: Vec<&str> = phrase.split(' ').collect();
    s.words
        .windows(want.len())
        .filter(|w| {
            w.iter()
                .zip(&want)
                .all(|(w, p)| w.kind != WordKind::Opaque && w.lower == *p)
                && w.windows(2).all(|p| adjacent(text, &p[0], &p[1]))
        })
        .map(|w| w[0].span.start..w[w.len() - 1].span.end)
        .collect()
}

/// Only white space between the words.
fn adjacent(text: &str, a: &Word, b: &Word) -> bool {
    text[a.span.end..b.span.start]
        .chars()
        .all(char::is_whitespace)
}

/// `to` with the capital letter of the words it replaces.
fn like(original: &str, to: &str) -> String {
    let mut c = to.chars();
    match c.next() {
        Some(f) if original.starts_with(char::is_uppercase) => f.to_uppercase().chain(c).collect(),
        _ => to.to_owned(),
    }
}
