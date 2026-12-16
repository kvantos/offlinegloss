//! Spelling with an installed English–English dictionary (research R3). "Is it in the
//! dictionary?" is not enough: dictionaries also list common misspellings as entries.

use std::collections::{BTreeMap, HashSet};

use super::{Context, Raw, like};
use crate::dict::ogdict::KeyKind;
use crate::dict::registry::{self, OpenDict};
use crate::dict::{Entry, EntryBody};
use crate::normalize::normalize_key;
use crate::paths::Paths;
use crate::userdata::db::UserDb;
use crate::write::text::{Span, WordKind};
use crate::write::{Category, Skipped};
use crate::{Result, lang::Lang};

pub const NO_DICTIONARY: &str = "no English–English dictionary";

/// The dictionaries and the user's own words that spelling is checked against.
#[derive(Default)]
pub struct Speller {
    dicts: Vec<OpenDict>,
    own_words: HashSet<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Verdict {
    Right,
    /// A known misspelling, with the right word when the dictionary names it.
    Wrong(Option<String>),
    Unknown,
}

impl Speller {
    /// Enabled dictionaries with English on both sides.
    pub fn open(db: &UserDb, paths: &Paths) -> Result<Self> {
        let en = |langs: &[String]| langs.iter().any(|l| l == Lang::En.as_str());
        Ok(Self {
            dicts: registry::open_enabled(db, paths, &[])?
                .into_iter()
                .filter(|d| {
                    let m = d.dict.meta();
                    en(&m.source_langs) && en(&m.target_langs)
                })
                .collect(),
            own_words: HashSet::new(),
        })
    }

    /// Words never reported as unknown.
    pub fn with_own_words(mut self, words: impl IntoIterator<Item = String>) -> Self {
        self.own_words = words.into_iter().map(|w| w.to_lowercase()).collect();
        self
    }

    fn check(&self, word: &str) -> Result<Verdict> {
        let key = normalize_key(word);
        let kinds = [KeyKind::Headword, KeyKind::Variant, KeyKind::Form];
        let mut fix = None;
        let mut wrong = false;
        for d in &self.dicts {
            for hit in d.dict.find(&key, &kinds)? {
                let bad_tags = hit.form_tags.as_deref().is_some_and(|t| {
                    t.contains("misspelling") || t.contains("proscribed") || t == "alternative"
                });
                if hit.kind == KeyKind::Form {
                    if bad_tags {
                        continue;
                    }
                    return Ok(Verdict::Right);
                }
                let entry = d.dict.entry(hit.entry_id)?;
                // "Teh", a surname, does not make "teh" right.
                if entry.headword != entry.headword.to_lowercase() {
                    continue;
                }
                match misspelling(&entry) {
                    None => return Ok(Verdict::Right),
                    Some(f) => {
                        wrong = true;
                        fix = fix.or(f);
                    }
                }
            }
        }
        Ok(if wrong {
            Verdict::Wrong(fix)
        } else {
            Verdict::Unknown
        })
    }

    /// Like [`Speller::check`]; a hyphenated word is right when its parts are.
    fn check_word(&self, word: &str) -> Result<Verdict> {
        let v = self.check(word)?;
        if v != Verdict::Unknown || !word.contains('-') {
            return Ok(v);
        }
        for part in word.split('-') {
            if part.chars().count() > 1
                && !self.own_words.contains(part)
                && self.check(part)? == Verdict::Unknown
            {
                return Ok(Verdict::Unknown);
            }
        }
        Ok(Verdict::Right)
    }
}

/// `Some` when every sense says "misspelling of …"; inside, the right word if named.
fn misspelling(entry: &Entry) -> Option<Option<String>> {
    let EntryBody::Structured { senses, .. } = &entry.body else {
        return None;
    };
    let right = |gloss: &str| {
        let at = gloss.to_lowercase().find("misspelling of ")?;
        let rest = gloss.get(at + "misspelling of ".len()..)?;
        let w: String = rest
            .chars()
            .take_while(|c| c.is_alphabetic() || matches!(c, '-' | '\'' | '’' | ' '))
            .collect();
        (!w.trim().is_empty()).then(|| w.trim().to_owned())
    };
    let bad = |s: &crate::dict::Sense| {
        s.tags.iter().any(|t| t == "misspelling") || right(&s.gloss).is_some()
    };
    (!senses.is_empty() && senses.iter().all(bad))
        .then(|| senses.iter().find_map(|s| right(&s.gloss)))
}

pub fn check(cx: &Context, speller: &Speller, out: &mut Vec<Raw>) -> Result<Option<Skipped>> {
    if speller.dicts.is_empty() {
        return Ok(Some(Skipped {
            check: "spelling".into(),
            reason: NO_DICTIONARY.into(),
        }));
    }
    let text = cx.doc.text;
    // The same word once, with all its places and those where it must be in the dictionary.
    let mut found: BTreeMap<String, (Vec<Span>, Vec<Span>)> = BTreeMap::new();
    for s in cx.sentences() {
        let quoted = quotes(text, &s.span);
        for w in s.words.iter().filter(|w| w.kind == WordKind::Word) {
            // Other scripts and "e.g" are not English words to check.
            if !w.lower.is_ascii() || w.lower.contains('.') || w.lower.len() < 2 {
                continue;
            }
            let base = w.lower.strip_suffix("'s").unwrap_or(&w.lower);
            let len = w.span.start + base.len();
            let capital = text[w.span.clone()].chars().any(char::is_uppercase);
            let in_quotes = quoted.iter().any(|q| q.contains(&w.span.start));
            let (all, plain) = found.entry(base.to_owned()).or_default();
            all.push(w.span.start..len);
            // Names and words in quotes are never reported as unknown.
            if !capital && !in_quotes {
                plain.push(w.span.start..len);
            }
        }
    }
    for (word, (all, plain)) in found {
        if speller.own_words.contains(&word) {
            continue;
        }
        let verdict = match cx.lang.misspellings.get(&word) {
            Some(right) => Verdict::Wrong(Some(right.clone())),
            None => speller.check_word(&word)?,
        };
        let (reason, fix, places) = match verdict {
            Verdict::Right => continue,
            Verdict::Wrong(fix) => ("spelling_known", fix, all),
            // Names, and contractions the dictionary lacks.
            Verdict::Unknown if plain.is_empty() || word.contains('\'') => continue,
            Verdict::Unknown => ("spelling_unknown", None, plain),
        };
        let first = &text[places[0].clone()];
        let fix = fix.map(|f| like(first, &f));
        out.push(
            Raw::new(
                Category::Spelling,
                if reason == "spelling_known" {
                    "misspelling"
                } else {
                    "unknown_word"
                },
                places,
                cx.lang.reason(reason, &[]),
            )
            .suggest(fix),
        );
    }
    Ok(None)
}

/// Parts of a sentence between double quotes.
fn quotes(text: &str, span: &Span) -> Vec<Span> {
    let mut out = Vec::new();
    let mut open = None;
    for (i, c) in text[span.clone()].char_indices() {
        let at = span.start + i;
        match (c, open) {
            ('“' | '«', _) => open = Some(at),
            ('"', None) => open = Some(at),
            ('”' | '»' | '"', Some(start)) => {
                out.push(start..at);
                open = None;
            }
            _ => {}
        }
    }
    out
}
