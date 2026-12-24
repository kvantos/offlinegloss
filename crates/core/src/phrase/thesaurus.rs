//! Synonyms from installed thesauri (009 research R3).
//!
//! A query matches headwords and variants first; only when they give no synonyms are
//! inflected forms tried, and their headword becomes the base form ("issued" → "issue"). Each sense with
//! other words is one group. Per word class at most [`MAX_SENSES`] groups are shown, and
//! dated and offensive words only with `all`; what is left out is counted in `hidden`.

use std::collections::HashSet;

use super::{Group, Kind, PhraseItem, Register, Source};
use crate::Result;
use crate::dict::ogdict::KeyKind;
use crate::dict::registry::OpenDict;
use crate::dict::{Entry, EntryBody, Synonym};
use crate::normalize::normalize_key;

/// Senses shown per word class without `all` (R3).
pub const MAX_SENSES: usize = 5;

/// Synonym groups for one query.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ThesaurusHits {
    /// The headword found when the query is an inflected form.
    pub base_form: Option<String>,
    pub groups: Vec<Group>,
    /// Senses and synonyms left out (data-model.md §2 PhraseResult.hidden).
    pub hidden: usize,
}

/// Entries of `key` in `dicts` with one of the key `kinds`.
pub fn entries(dicts: &[OpenDict], key: &str, kinds: &[KeyKind]) -> Result<Vec<Entry>> {
    let mut out = Vec::new();
    for d in dicts {
        let mut seen = HashSet::new();
        for hit in d.dict.find(key, kinds)? {
            if seen.insert(hit.entry_id) {
                out.push(d.dict.entry(hit.entry_id)?);
            }
        }
    }
    Ok(out)
}

/// Synonym groups of `query`, limited to word class `pos` when given. Headwords and
/// variants first; inflected forms only when those give no group ("improved" is an adjective
/// without synonyms in WordNet, so the verb "improve" is shown).
pub fn search(
    dicts: &[OpenDict],
    query: &str,
    all: bool,
    pos: Option<&str>,
) -> Result<ThesaurusHits> {
    let key = normalize_key(query);
    if key.is_empty() {
        return Ok(ThesaurusHits::default());
    }
    for (kinds, by_form) in [
        (&[KeyKind::Headword, KeyKind::Variant][..], false),
        (&[KeyKind::Form][..], true),
    ] {
        let found = entries(dicts, &key, kinds)?;
        let base_form = found
            .first()
            .filter(|_| by_form)
            .map(|e| e.headword.clone());
        let mut out = groups_of(found, &key, all, pos);
        if !out.groups.is_empty() {
            out.base_form = base_form;
            return Ok(out);
        }
    }
    Ok(ThesaurusHits::default())
}

fn groups_of(found: Vec<Entry>, key: &str, all: bool, pos: Option<&str>) -> ThesaurusHits {
    let mut out = ThesaurusHits::default();
    // Senses shown so far per word class.
    let mut shown: Vec<(String, usize)> = Vec::new();
    for e in found {
        let class = e.pos.clone().unwrap_or_default();
        if pos.is_some_and(|p| p != class) {
            continue;
        }
        let EntryBody::Structured { senses, .. } = &e.body else {
            continue;
        };
        let own = [key.to_owned(), normalize_key(&e.headword)];
        for sense in senses {
            let (results, left_out) = sense_results(&sense.synonyms, &own, all);
            if results.is_empty() {
                continue;
            }
            let n = match shown.iter_mut().find(|(c, _)| *c == class) {
                Some((_, n)) => n,
                None => {
                    shown.push((class.clone(), 0));
                    &mut shown.last_mut().expect("just pushed").1
                }
            };
            if !all && *n >= MAX_SENSES {
                out.hidden += 1;
                continue;
            }
            *n += 1;
            out.hidden += left_out;
            out.groups.push(Group {
                kind: Kind::Synonym,
                pos: e.pos.clone(),
                meaning: Some(sense.gloss.clone()),
                example: sense.examples.first().map(|x| x.text.clone()),
                function: None,
                results,
            });
        }
    }
    out
}

/// Order of a synonym inside its group (data-model.md §2): unknown, neutral and formal
/// first, then informal, dated, offensive.
fn rank(s: &Synonym) -> u8 {
    if s.l.iter().any(|l| l == "offensive") {
        3
    } else if s.l.iter().any(|l| l == "dated") {
        2
    } else if s.r.as_deref() == Some("informal") {
        1
    } else {
        0
    }
}

/// The results of one sense and how many words were left out (dated and offensive without
/// `all`). The query's own words and repeats are dropped.
fn sense_results(synonyms: &[Synonym], own: &[String], all: bool) -> (Vec<PhraseItem>, usize) {
    let mut seen: HashSet<String> = own.iter().cloned().collect();
    let mut list: Vec<&Synonym> = synonyms
        .iter()
        .filter(|s| seen.insert(normalize_key(&s.w)))
        .collect();
    list.sort_by_key(|s| rank(s));
    let mut left_out = 0;
    let mut out = Vec::new();
    for s in list {
        if !all && rank(s) >= 2 {
            left_out += 1;
            continue;
        }
        let register =
            s.r.as_deref()
                .and_then(Register::parse)
                .unwrap_or(Register::Unknown);
        let mut item = PhraseItem::new(s.w.clone(), register, Source::Thesaurus);
        item.labels = s.l.clone();
        out.push(item);
    }
    (out, left_out)
}

/// The word class of `word` in `sentence` when a simple cue before it makes it clear (US4):
/// `to` or a modal verb → verb; an article, possessive or demonstrative → noun.
pub fn word_class_in(sentence: &str, word: &str) -> Option<&'static str> {
    let at = super::find_words(sentence, word)?;
    let before = sentence[..at.start]
        .split(|c: char| !(c.is_alphanumeric() || c == '\'' || c == '’'))
        .rfind(|w| !w.is_empty())?
        .to_lowercase();
    const VERB: &[&str] = &[
        "to", "will", "would", "can", "could", "should", "must", "may", "might", "shall", "please",
        "let's", "don't", "didn't", "won't", "can't",
    ];
    const NOUN: &[&str] = &[
        "the", "a", "an", "this", "that", "these", "those", "my", "your", "his", "her", "its",
        "our", "their", "any", "some", "no", "every", "each",
    ];
    if VERB.contains(&before.as_str()) {
        Some("verb")
    } else if NOUN.contains(&before.as_str()) {
        Some("noun")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::word_class_in;

    #[test]
    fn word_class_cues() {
        assert_eq!(
            word_class_in("We need to address the problem.", "address"),
            Some("verb")
        );
        assert_eq!(
            word_class_in("Send it to my address, please.", "address"),
            Some("noun")
        );
        assert_eq!(word_class_in("Any issues with it?", "issues"), Some("noun"));
        assert_eq!(word_class_in("Old issues remain.", "issues"), None);
        assert_eq!(word_class_in("Please help me.", "help"), Some("verb"));
        assert_eq!(word_class_in("We need help.", "missing"), None);
    }
}
