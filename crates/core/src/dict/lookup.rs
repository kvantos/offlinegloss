//! Multi-dictionary lookup, ranking and suggestions (spec FR-002..FR-006, research.md R3).

use std::collections::HashMap;

use super::ogdict::{KeyHit, KeyKind};
use super::registry::OpenDict;
use super::{Entry, EntryHit, LookupQuery, LookupResult, MatchKind};
use crate::lang::{Lang, ScriptGuess, detect_script, is_han};
use crate::normalize::{normalize_key, pinyin_key};
use crate::{CoreError, Result};

/// Number of suggestions offered when nothing is found (spec US1 scenario 6).
pub const SUGGESTION_LIMIT: usize = 10;

const EXACT_KINDS: &[KeyKind] = &[KeyKind::Headword, KeyKind::Variant, KeyKind::Form];
const PREFIX_KINDS: &[KeyKind] = &[KeyKind::Headword, KeyKind::Variant];

struct Prepared {
    raw: String,
    norm: String,
    pinyin: Option<String>,
    detected: Option<Lang>,
}

fn prepare(text: &str, forced: Option<Lang>) -> Result<Prepared> {
    let raw = text.trim().to_owned();
    if raw.is_empty() {
        return Err(CoreError::InvalidInput("query must not be empty".into()));
    }
    let guess = match forced {
        Some(l) => ScriptGuess::Lang(l),
        None => detect_script(&raw),
    };
    let pinyin = match guess {
        ScriptGuess::Latin | ScriptGuess::Lang(Lang::Zh) => pinyin_key(&raw),
        _ => None,
    };
    Ok(Prepared {
        norm: normalize_key(&raw),
        raw,
        pinyin,
        detected: guess.lang(),
    })
}

/// Dictionaries to search: all, or with `--lang` only those whose source
/// languages include it (or are unknown, `und`).
fn select(dicts: &[OpenDict], lang: Option<Lang>) -> Vec<(usize, &OpenDict)> {
    dicts
        .iter()
        .enumerate()
        .filter(|(_, d)| match lang {
            None => true,
            Some(l) => d
                .dict
                .meta()
                .source_langs
                .iter()
                .any(|s| s == l.as_str() || s == "und"),
        })
        .collect()
}

#[derive(Default)]
struct Collector {
    order: Vec<(usize, i64)>,
    best: HashMap<(usize, i64), MatchKind>,
}

impl Collector {
    fn add(&mut self, dict_idx: usize, entry_id: i64, kind: MatchKind) {
        let key = (dict_idx, entry_id);
        match self.best.get_mut(&key) {
            None => {
                self.order.push(key);
                self.best.insert(key, kind);
            }
            Some(existing) => {
                if let (MatchKind::Form { tags: a, .. }, MatchKind::Form { tags: Some(b), .. }) =
                    (&mut *existing, &kind)
                {
                    // Same lemma reached through one form with several readings,
                    // e.g. "книги" = genitive singular; nominative plural.
                    match a {
                        Some(a) if !a.split("; ").any(|t| t == b) => {
                            a.push_str("; ");
                            a.push_str(b);
                        }
                        None => *a = Some(b.clone()),
                        _ => {}
                    }
                } else if kind.rank() < existing.rank() {
                    *existing = kind;
                }
            }
        }
    }
}

fn classify(hit: &KeyHit, raw: &str, entry: &Entry) -> MatchKind {
    match hit.kind {
        KeyKind::Headword if entry.headword == raw => MatchKind::Exact,
        KeyKind::Headword => MatchKind::Normalized,
        KeyKind::Variant => MatchKind::Variant,
        KeyKind::Form => MatchKind::Form {
            form: hit.form.clone().unwrap_or_else(|| raw.to_owned()),
            tags: hit.form_tags.clone(),
        },
        KeyKind::Pinyin => MatchKind::Pinyin,
    }
}

/// Looks `q` up in `dicts` (enabled dictionaries in registry order).
///
/// Results are grouped by dictionary order (FR-005); within a dictionary they
/// are ordered by match priority (FR-002), then shorter headword, then entry id.
/// Prefix matches are returned only when nothing better matched anywhere; if
/// there are none either, `suggestions` is filled instead.
pub fn lookup(dicts: &[OpenDict], q: &LookupQuery) -> Result<LookupResult> {
    let p = prepare(&q.text, q.lang)?;
    let selected = select(dicts, q.lang);
    let mut entries: HashMap<(usize, i64), Entry> = HashMap::new();
    let mut found = Collector::default();

    for &(idx, d) in &selected {
        let mut hits = d.dict.find(&p.norm, EXACT_KINDS)?;
        if let Some(pin) = &p.pinyin {
            hits.extend(d.dict.find(pin, &[KeyKind::Pinyin])?);
        }
        for hit in hits {
            let entry = match entries.entry((idx, hit.entry_id)) {
                std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                std::collections::hash_map::Entry::Vacant(v) => {
                    v.insert(d.dict.entry(hit.entry_id)?)
                }
            };
            found.add(idx, hit.entry_id, classify(&hit, &p.raw, entry));
        }
    }

    if found.order.is_empty() {
        for &(idx, d) in &selected {
            let mut hits = d.dict.prefix_entries(&p.norm, PREFIX_KINDS, q.limit)?;
            if let Some(pin) = &p.pinyin {
                hits.extend(d.dict.prefix_entries(pin, &[KeyKind::Pinyin], q.limit)?);
            }
            for hit in hits {
                entries
                    .entry((idx, hit.entry_id))
                    .or_insert(d.dict.entry(hit.entry_id)?);
                found.add(idx, hit.entry_id, MatchKind::Prefix);
            }
        }
    }

    let mut hits: Vec<(usize, i64, EntryHit)> = found
        .order
        .iter()
        .map(|key| {
            let (idx, entry_id) = *key;
            let d = &dicts[idx];
            (
                idx,
                entry_id,
                EntryHit {
                    dict_id: d.id.clone(),
                    dict_name: d.name.clone(),
                    matched: found.best[key].clone(),
                    entry: entries.remove(key).expect("entry loaded for every hit"),
                },
            )
        })
        .collect();
    hits.sort_by(|(ia, ea, a), (ib, eb, b)| {
        (ia, a.matched.rank(), a.entry.headword.chars().count(), ea).cmp(&(
            ib,
            b.matched.rank(),
            b.entry.headword.chars().count(),
            eb,
        ))
    });
    hits.truncate(q.limit);

    let suggestions = if hits.is_empty() {
        shortened_suggestions(&selected, &p.norm)?
    } else {
        Vec::new()
    };

    Ok(LookupResult {
        query: p.raw,
        detected_lang: p.detected,
        hits: hits.into_iter().map(|(_, _, h)| h).collect(),
        suggestions,
    })
}

/// Shortens the normalized query one character at a time (minimum one Han
/// character or two other characters) until some headword starts with it.
fn shortened_suggestions(selected: &[(usize, &OpenDict)], norm: &str) -> Result<Vec<String>> {
    let chars: Vec<char> = norm.chars().collect();
    let min = if chars.first().copied().is_some_and(is_han) {
        1
    } else {
        2
    };
    for len in (min..chars.len()).rev() {
        let prefix: String = chars[..len].iter().collect();
        let mut out = Vec::new();
        for &(_, d) in selected {
            for h in d
                .dict
                .prefix_headwords(&prefix, PREFIX_KINDS, SUGGESTION_LIMIT)?
            {
                if !out.contains(&h) {
                    out.push(h);
                }
            }
        }
        if !out.is_empty() {
            out.truncate(SUGGESTION_LIMIT);
            return Ok(out);
        }
    }
    Ok(Vec::new())
}

/// Headwords starting with `prefix` (FR-006), across dictionaries in order.
pub fn suggest(
    dicts: &[OpenDict],
    prefix: &str,
    lang: Option<Lang>,
    limit: usize,
) -> Result<Vec<String>> {
    let p = prepare(prefix, lang)?;
    let mut out: Vec<String> = Vec::new();
    for (_, d) in select(dicts, lang) {
        let mut words = d.dict.prefix_headwords(&p.norm, PREFIX_KINDS, limit)?;
        if let Some(pin) = &p.pinyin {
            words.extend(d.dict.prefix_headwords(pin, &[KeyKind::Pinyin], limit)?);
        }
        for w in words {
            if !out.contains(&w) {
                out.push(w);
            }
        }
    }
    out.truncate(limit);
    Ok(out)
}
