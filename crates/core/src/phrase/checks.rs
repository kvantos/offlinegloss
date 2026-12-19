//! Checks on model answers and confirmation against dictionaries (009 data-model.md §2
//! checks 1–6; research R4, R5). Nothing the model says is shown before it passed here.

use std::collections::{BTreeSet, HashSet};

use serde_json::Value;

use super::en::{self, FUNCTION_WORDS, OBJECTS, PARTICLES, PLACEHOLDERS, POSSESSIVES};
use super::prompt::max_per_kind;
use super::{Group, Kind, PhraseItem, PhraseQuery, Register, Source};
use crate::Result;
use crate::dict::ogdict::KeyKind;
use crate::dict::registry::{self, OpenDict};
use crate::dict::{Entry, EntryBody};
use crate::normalize::normalize_key;
use crate::paths::Paths;
use crate::userdata::db::UserDb;
use crate::write::Skipped;

/// `skipped` reason when no English dictionary can confirm expressions.
pub const NO_ENGLISH_DICTIONARY: &str =
    "no English dictionary installed to confirm expressions (offlinegloss dict install wikt-en-en)";

/// One result of an `ideas` answer, before the checks.
#[derive(Debug, Clone, PartialEq)]
pub struct Raw {
    pub kind: Kind,
    pub text: String,
    pub meaning: Option<String>,
    pub register: Register,
    pub example: Option<String>,
}

/// Reads an `ideas` answer; `None` when it cannot be read. Results with a kind that is not a
/// model kind, or without text, are left out here.
pub fn parse_ideas(raw: &str) -> Option<Vec<Raw>> {
    let v = crate::write::analyze::json_value(raw, '{', '}')?;
    let items = v.get("results")?.as_array()?;
    let s = |item: &Value, key: &str| {
        item.get(key)
            .and_then(Value::as_str)
            .map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|s| !s.is_empty())
    };
    Some(
        items
            .iter()
            .filter_map(|item| {
                let kind: Kind = serde_json::from_value(item.get("kind")?.clone()).ok()?;
                Some(Raw {
                    kind,
                    text: s(item, "text")?,
                    meaning: s(item, "meaning"),
                    register: s(item, "register")
                        .and_then(|r| Register::parse(&r))
                        .unwrap_or(Register::Unknown),
                    example: s(item, "example"),
                })
                .filter(|r| r.kind.is_model())
            })
            .collect(),
    )
}

/// The checked results of one answer.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Checked {
    /// Model kinds in the order of data-model.md §2.
    pub groups: Vec<Group>,
    pub skipped: Vec<Skipped>,
    /// Results that did not pass.
    pub dropped: usize,
}

/// The enabled English dictionaries (kind `dictionary`) that can confirm expressions.
pub fn english_dictionaries(db: &UserDb, paths: &Paths) -> Result<Vec<OpenDict>> {
    Ok(registry::open_enabled(db, paths, &[])?
        .into_iter()
        .filter(|d| d.dict.meta().source_langs.iter().any(|l| l == "en"))
        .collect())
}

/// Lowercase, one space, `’` as `'`, without final punctuation: how results are compared.
fn norm(s: &str) -> String {
    s.replace('’', "'")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
        .trim_end_matches(['.', '!', '?', ',', ';', ':'])
        .trim()
        .to_owned()
}

/// Checks 1–6 on the results of an `ideas` answer for `q`, with `dicts` the English
/// dictionaries.
pub fn check_ideas(q: &PhraseQuery, raw: Vec<Raw>, dicts: &[OpenDict]) -> Result<Checked> {
    let mut out = Checked::default();
    let query = norm(q.text());
    let mut seen: HashSet<String> = HashSet::new();
    let mut items: Vec<(Kind, PhraseItem)> = Vec::new();
    let mut unconfirmable = false;
    for r in raw {
        // 1–2: the query, repeats, results without meaning or example.
        let key = norm(&r.text);
        if key.is_empty() || key == query || !seen.insert(key) {
            out.dropped += 1;
            continue;
        }
        let filled = |s: Option<String>| s.filter(|s| !s.trim().is_empty());
        let (Some(meaning), Some(example)) = (filled(r.meaning), filled(r.example)) else {
            out.dropped += 1;
            continue;
        };
        let mut kind = r.kind;
        let mut item = PhraseItem {
            meaning: Some(meaning),
            example: Some(example),
            ..PhraseItem::new(r.text, r.register, Source::Model)
        };
        // 5: phrasal verbs of another shape.
        if kind == Kind::PhrasalVerb {
            kind = phrasal_verb_kind(dicts, &item.text)?;
        }
        // A kind that was not asked for (an engine without the grammar, or a relabel).
        if !q.wants(kind) {
            out.dropped += 1;
            continue;
        }
        // 6: confirmation; the dictionary's register wins.
        if kind != Kind::Phrasing {
            if dicts.is_empty() {
                unconfirmable = true;
                item.confirmed = Some(false);
            } else {
                let c = confirm(dicts, &item.text, kind)?;
                item.confirmed = Some(c.is_some());
                if let Some(r) = c.and_then(|c| c.register) {
                    item.register = r;
                }
            }
            if kind == Kind::Saying && item.confirmed != Some(true) {
                out.dropped += 1;
                continue;
            }
        }
        // 4: the register asked for.
        if let Some(r) = q.register
            && item.register != r
            && item.register != Register::Unknown
        {
            out.dropped += 1;
            continue;
        }
        items.push((kind, item));
    }
    if unconfirmable {
        out.skipped.push(Skipped {
            check: "confirm".into(),
            reason: NO_ENGLISH_DICTIONARY.into(),
        });
    }
    for kind in Kind::ALL.into_iter().filter(|k| k.is_model()) {
        let mut results: Vec<PhraseItem> = items
            .iter()
            .filter(|(k, _)| *k == kind)
            .map(|(_, i)| i.clone())
            .collect();
        if results.len() > max_per_kind(kind) {
            out.dropped += results.len() - max_per_kind(kind);
            results.truncate(max_per_kind(kind));
        }
        if !results.is_empty() {
            out.groups.push(Group {
                kind,
                pos: None,
                meaning: None,
                example: None,
                function: None,
                results,
            });
        }
    }
    Ok(out)
}

fn words(s: &str) -> Vec<String> {
    norm(s)
        .split(' ')
        .map(|w| w.trim_matches([',', ';', ':', '"', '(', ')']).to_owned())
        .filter(|w| !w.is_empty())
        .collect()
}

fn is(list: &[&str], w: &str) -> bool {
    list.contains(&w)
}

/// "verb + 1–2 particles", with at most one placeholder object: "give up", "come up with",
/// "put something off", "look after someone".
pub fn has_phrasal_verb_shape(text: &str) -> bool {
    let w = words(text);
    if w.len() < 2 || is(PLACEHOLDERS, &w[0]) {
        return false;
    }
    let particles = w[1..].iter().filter(|x| is(PARTICLES, x)).count();
    let placeholders = w[1..].iter().filter(|x| is(PLACEHOLDERS, x)).count();
    (1..=2).contains(&particles) && placeholders <= 1 && particles + placeholders == w.len() - 1
}

/// The kind of a result the model called a phrasal verb (check 5): kept when it has the
/// shape, or when its verb + particles are a dictionary entry and the rest is an object
/// ("turn down an offer"); an idiom when the dictionary tags the whole text idiomatic; else a
/// phrasing.
fn phrasal_verb_kind(dicts: &[OpenDict], text: &str) -> Result<Kind> {
    if has_phrasal_verb_shape(text) {
        return Ok(Kind::PhrasalVerb);
    }
    if lookup_variants(dicts, text)?.is_some_and(|found| found.idiomatic) {
        return Ok(Kind::Idiom);
    }
    let w = words(text);
    let core: Vec<&str> = std::iter::once(w[0].as_str())
        .chain(
            w[1..]
                .iter()
                .take_while(|x| is(PARTICLES, x))
                .take(2)
                .map(String::as_str),
        )
        .collect();
    if core.len() >= 2 && core.len() < w.len() && !lookup(dicts, &core.join(" "))?.is_empty() {
        return Ok(Kind::PhrasalVerb);
    }
    Ok(Kind::Phrasing)
}

/// What a dictionary says about an expression it lists.
#[derive(Debug, Clone, PartialEq)]
pub struct Confirmation {
    /// The headword that matched.
    pub headword: String,
    /// The whole text matched (not only a shorter run).
    pub whole: bool,
    pub idiomatic: bool,
    /// An entry of word class `phrase` or `proverb`, where Wiktionary puts sayings.
    pub proverb: bool,
    /// `informal` or `formal` when every sense of the entry says so; only for whole matches.
    pub register: Option<Register>,
}

/// Looks up `text` of `kind` in `dicts` (R5): the whole text, also with possessives as
/// "one's" or "someone's" and objects as "someone" or "something" and without placeholders;
/// for idioms and phrasal verbs also a shorter run of 2+ words with a content word. Only
/// entries of 2+ words count (a one-word entry says nothing about an expression), and for a
/// saying only a whole match on an entry of word class `phrase` or `proverb`.
pub fn confirm(dicts: &[OpenDict], text: &str, kind: Kind) -> Result<Option<Confirmation>> {
    let saying = kind == Kind::Saying;
    let found = lookup_variants(dicts, text)?.filter(|c| !saying || c.proverb);
    if found.is_some() || saying {
        return Ok(found);
    }
    let w = words(text);
    for variant in [
        w.clone(),
        replace(&w, POSSESSIVES, "one's", OBJECTS, "someone"),
        replace(&w, POSSESSIVES, "someone's", OBJECTS, "something"),
    ] {
        for len in (2..variant.len()).rev() {
            for run in variant.windows(len) {
                let content = run
                    .iter()
                    .any(|x| !is(FUNCTION_WORDS, x) && !is(PLACEHOLDERS, x));
                if !content {
                    continue;
                }
                let entries = lookup(dicts, &run.join(" "))?;
                if let Some(e) = entries.first() {
                    return Ok(Some(Confirmation {
                        headword: e.headword.clone(),
                        whole: false,
                        idiomatic: is_idiomatic(&entries),
                        proverb: is_proverb(&entries),
                        register: None,
                    }));
                }
            }
        }
    }
    Ok(None)
}

fn replace(w: &[String], a: &[&str], a_by: &str, b: &[&str], b_by: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for x in w {
        // "her" is both: as a possessive it comes before a word, as an object at the end.
        let next_is_word = out.len() + 1 < w.len();
        let by = if is(a, x) && (next_is_word || !is(b, x)) {
            a_by
        } else if is(b, x) {
            b_by
        } else {
            x.as_str()
        };
        out.push(by.to_owned());
    }
    out
}

/// The whole text and its variants.
fn lookup_variants(dicts: &[OpenDict], text: &str) -> Result<Option<Confirmation>> {
    let w = words(text);
    if w.is_empty() {
        return Ok(None);
    }
    let without: Vec<String> = w.iter().filter(|x| !is(PLACEHOLDERS, x)).cloned().collect();
    let mut tried = HashSet::new();
    for variant in [
        norm(text),
        w.join(" "),
        replace(&w, POSSESSIVES, "one's", OBJECTS, "someone").join(" "),
        replace(&w, POSSESSIVES, "one's", OBJECTS, "something").join(" "),
        replace(&w, POSSESSIVES, "someone's", OBJECTS, "someone").join(" "),
        replace(&w, POSSESSIVES, "someone's", OBJECTS, "something").join(" "),
        without.join(" "),
    ] {
        if variant.split(' ').count() < 1 || !tried.insert(variant.clone()) {
            continue;
        }
        let entries = lookup(dicts, &variant)?;
        if let Some(e) = entries.first() {
            return Ok(Some(Confirmation {
                headword: e.headword.clone(),
                whole: true,
                idiomatic: is_idiomatic(&entries),
                proverb: is_proverb(&entries),
                register: register(&entries),
            }));
        }
    }
    Ok(None)
}

/// Entries of 2+ words with `key` as headword, variant or form.
fn lookup(dicts: &[OpenDict], key: &str) -> Result<Vec<Entry>> {
    let key = normalize_key(key);
    if key.is_empty() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for d in dicts {
        let mut ids = HashSet::new();
        for hit in d
            .dict
            .find(&key, &[KeyKind::Headword, KeyKind::Variant, KeyKind::Form])?
        {
            if ids.insert(hit.entry_id) {
                let e = d.dict.entry(hit.entry_id)?;
                if e.headword.split_whitespace().count() >= 2 {
                    out.push(e);
                }
            }
        }
    }
    Ok(out)
}

fn is_proverb(entries: &[Entry]) -> bool {
    entries
        .iter()
        .any(|e| matches!(e.pos.as_deref(), Some("phrase" | "proverb")))
}

fn sense_tags(entries: &[Entry]) -> Vec<&[String]> {
    entries
        .iter()
        .filter_map(|e| match &e.body {
            EntryBody::Structured { senses, .. } => Some(senses),
            _ => None,
        })
        .flatten()
        .map(|s| s.tags.as_slice())
        .collect()
}

fn is_idiomatic(entries: &[Entry]) -> bool {
    sense_tags(entries)
        .iter()
        .any(|tags| tags.iter().any(|t| t == "idiomatic"))
}

/// A register every sense agrees on (the strict rule of the thesaurus build).
fn register(entries: &[Entry]) -> Option<Register> {
    let mut agreed: Option<BTreeSet<&'static str>> = None;
    for tags in sense_tags(entries) {
        let marks: BTreeSet<&'static str> = tags
            .iter()
            .filter_map(|t| en::register_of_tag(t))
            .map(Register::as_str)
            .collect();
        agreed = Some(match agreed {
            None => marks,
            Some(a) => a.intersection(&marks).copied().collect(),
        });
    }
    let agreed = agreed?;
    if agreed.len() == 1 {
        agreed.into_iter().next().and_then(Register::parse)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes() {
        for ok in [
            "give up",
            "come up with",
            "put something off",
            "look after someone",
            "Back out.",
        ] {
            assert!(has_phrasal_verb_shape(ok), "{ok}");
        }
        for no in [
            "reboot",
            "go back to the drawing board",
            "turn down an offer",
            "up and away",
            "make a fresh start",
        ] {
            assert!(!has_phrasal_verb_shape(no), "{no}");
        }
    }

    #[test]
    fn possessives_and_objects() {
        let w = words("work my fingers to the bone");
        assert_eq!(
            replace(&w, POSSESSIVES, "one's", OBJECTS, "someone").join(" "),
            "work one's fingers to the bone"
        );
        let w = words("tell her");
        assert_eq!(
            replace(&w, POSSESSIVES, "one's", OBJECTS, "someone").join(" "),
            "tell someone"
        );
        assert_eq!(norm("  See  eye to eye. "), "see eye to eye");
        assert_eq!(norm("Don’t"), "don't");
    }
}
