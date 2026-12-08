//! Word explanation: request, result, parsing and validation of the model's JSON (FR-017 –
//! FR-021, research R8, data-model.md §5).

use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use super::grammar::{MAX_EXAMPLES, MAX_NOTES_CHARS, MAX_SENSES, MAX_STRING_CHARS};
use crate::CoreError;
use crate::dict::render::entry_to_text;
use crate::dict::{EntryHit, MatchKind};
use crate::lang::{self, Lang};

/// Longest word or phrase accepted, in characters.
pub const MAX_WORD_CHARS: usize = 100;
/// Longest context sentence accepted, in characters.
pub const MAX_CONTEXT_CHARS: usize = 1000;
/// Dictionary entries shown and given to the model.
pub const DICTIONARY_HITS: usize = 3;
/// Each entry given to the model is cut to about this many characters.
pub const REFERENCE_CHARS: usize = 600;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExplainRequest {
    pub word: String,
    pub context: Option<String>,
    /// Explanation language.
    pub lang: Lang,
    /// Language of the word (detected when `None`).
    pub from: Option<Lang>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Example {
    pub source: String,
    pub translation: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StructuredExplanation {
    pub lemma: String,
    pub pos: String,
    pub pronunciation: Option<String>,
    pub meaning_in_context: Option<String>,
    pub senses: Vec<String>,
    pub examples: Vec<Example>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ExplanationBody {
    Structured(StructuredExplanation),
    /// FR-020 fallback: readable text from an answer that is not a valid explanation.
    Unstructured {
        text: String,
    },
}

impl<'de> Deserialize<'de> for ExplanationBody {
    fn deserialize<D: Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        let v = Value::deserialize(de)?;
        if v.get("structured").and_then(Value::as_bool) == Some(true) {
            StructuredExplanation::deserialize(v)
                .map(ExplanationBody::Structured)
                .map_err(serde::de::Error::custom)
        } else {
            let text = v.get("text").and_then(Value::as_str).unwrap_or_default();
            Ok(ExplanationBody::Unstructured {
                text: text.to_owned(),
            })
        }
    }
}

/// `{"structured": true, …fields}` or `{"structured": false, "text": …}` (contracts/cli.md).
impl Serialize for ExplanationBody {
    fn serialize<S: Serializer>(&self, ser: S) -> Result<S::Ok, S::Error> {
        match self {
            ExplanationBody::Structured(s) => {
                let Value::Object(fields) =
                    serde_json::to_value(s).map_err(serde::ser::Error::custom)?
                else {
                    unreachable!("a struct serializes to an object")
                };
                let mut m = ser.serialize_map(Some(fields.len() + 1))?;
                m.serialize_entry("structured", &true)?;
                for (k, v) in &fields {
                    m.serialize_entry(k, v)?;
                }
                m.end()
            }
            ExplanationBody::Unstructured { text } => {
                let mut m = ser.serialize_map(Some(2))?;
                m.serialize_entry("structured", &false)?;
                m.serialize_entry("text", text)?;
                m.end()
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Explanation {
    pub word: String,
    pub context: Option<String>,
    pub lang: Lang,
    /// Language of the word.
    pub from: Lang,
    #[serde(rename = "model")]
    pub model_id: String,
    pub dictionary: Vec<EntryHit>,
    pub backed_by_dictionary: bool,
    #[serde(rename = "explanation")]
    pub body: ExplanationBody,
}

/// Checks the word and context; returns them trimmed (empty context → `None`).
pub fn validate(word: &str, context: Option<&str>) -> Result<(String, Option<String>), CoreError> {
    let word = word.trim();
    if word.is_empty() {
        return Err(CoreError::InvalidInput("word must not be empty".into()));
    }
    if word.chars().count() > MAX_WORD_CHARS {
        return Err(CoreError::InvalidInput(format!(
            "word is longer than {MAX_WORD_CHARS} characters; use `translate` for longer text"
        )));
    }
    let context = context.map(str::trim).filter(|c| !c.is_empty());
    if let Some(c) = context {
        if c.chars().count() > MAX_CONTEXT_CHARS {
            return Err(CoreError::InvalidInput(format!(
                "context is longer than {MAX_CONTEXT_CHARS} characters"
            )));
        }
    }
    Ok((word.to_owned(), context.map(str::to_owned)))
}

/// Dictionary entries for the explanation: the top hits that are about this word (prefix
/// matches are about other words and are left out).
pub fn dictionary_hits(hits: &[EntryHit]) -> Vec<EntryHit> {
    hits.iter()
        .filter(|h| h.matched != MatchKind::Prefix)
        .take(DICTIONARY_HITS)
        .cloned()
        .collect()
}

/// Language of the word: `--from`, else Chinese if it was found by pinyin, else its script.
pub fn word_lang(word: &str, from: Option<Lang>, hits: &[EntryHit]) -> Result<Lang, CoreError> {
    if let Some(l) = from {
        return Ok(l);
    }
    if hits.first().is_some_and(|h| h.matched == MatchKind::Pinyin) {
        return Ok(Lang::Zh);
    }
    lang::dominant_lang(word).ok_or_else(|| {
        CoreError::InvalidInput(format!(
            "cannot tell the language of '{word}'; give it with --from zh|en|ru"
        ))
    })
}

/// Base form resolved by the dictionary (exact, normalized, variant, inflected form or
/// pinyin match): the headword of the first such hit.
pub fn dictionary_lemma(hits: &[EntryHit]) -> Option<&str> {
    hits.iter()
        .find(|h| h.matched != MatchKind::Prefix)
        .map(|h| h.entry.headword.as_str())
}

/// The dictionary reference given to the model: each entry as text, cut to about
/// [`REFERENCE_CHARS`] characters.
pub fn dictionary_reference(hits: &[EntryHit]) -> Vec<String> {
    hits.iter()
        .map(|h| truncate_chars(entry_to_text(&h.entry).trim(), REFERENCE_CHARS))
        .collect()
}

fn truncate_chars(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((i, _)) => format!("{}…", s[..i].trim_end()),
        None => s.to_owned(),
    }
}

/// Why an answer is not a usable explanation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Invalid {
    NotJson,
    Missing(&'static str),
    NoSense,
}

/// The JSON object in `raw` (code fences and text around it are ignored).
fn json_object(raw: &str) -> Option<serde_json::Map<String, Value>> {
    let raw = super::strip_think(raw);
    let start = raw.find('{')?;
    let end = raw.rfind('}')?;
    if end < start {
        return None;
    }
    match serde_json::from_str(&raw[start..=end]) {
        Ok(Value::Object(m)) => Some(m),
        _ => None,
    }
}

fn opt_string(m: &serde_json::Map<String, Value>, key: &str, max: usize) -> Option<String> {
    m.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| truncate_chars(s, max))
}

/// A sense must be a short meaning: at least two letters, not a JSON fragment (the spike
/// saw `", "`, `", {"` and whole objects as senses). A leading "1. " is removed.
fn clean_sense(s: &str) -> Option<String> {
    let s = s.trim();
    let s = match s.split_once(['.', ')']) {
        Some((n, rest)) if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) => rest.trim(),
        _ => s,
    };
    let letters = s.chars().filter(|c| c.is_alphabetic()).count();
    (letters >= 2 && !s.starts_with(['{', '[', '"', ',']))
        .then(|| truncate_chars(s, MAX_STRING_CHARS))
}

/// Parses and validates a model answer (research R8): `lemma` and `pos` non-empty, at
/// least one valid sense; empty optional strings become `None`; lists are cut to the
/// grammar's limits.
pub fn parse(raw: &str) -> Result<StructuredExplanation, Invalid> {
    let m = json_object(raw).ok_or(Invalid::NotJson)?;
    let lemma = opt_string(&m, "lemma", MAX_STRING_CHARS).ok_or(Invalid::Missing("lemma"))?;
    let pos = opt_string(&m, "pos", MAX_STRING_CHARS).ok_or(Invalid::Missing("pos"))?;
    let senses: Vec<String> = m
        .get("senses")
        .and_then(Value::as_array)
        .ok_or(Invalid::Missing("senses"))?
        .iter()
        .filter_map(Value::as_str)
        .filter_map(clean_sense)
        .take(MAX_SENSES)
        .collect();
    if senses.is_empty() {
        return Err(Invalid::NoSense);
    }
    let examples = m
        .get("examples")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|e| {
                    let e = e.as_object()?;
                    Some(Example {
                        source: opt_string(e, "source", MAX_STRING_CHARS)?,
                        translation: opt_string(e, "translation", MAX_STRING_CHARS)?,
                    })
                })
                .take(MAX_EXAMPLES)
                .collect()
        })
        .unwrap_or_default();
    Ok(StructuredExplanation {
        lemma,
        pos,
        pronunciation: opt_string(&m, "pronunciation", MAX_STRING_CHARS),
        meaning_in_context: opt_string(&m, "meaning_in_context", MAX_STRING_CHARS),
        senses,
        examples,
        notes: opt_string(&m, "notes", MAX_NOTES_CHARS),
    })
}

/// FR-018: when the dictionary resolved the word, its headword is the base form,
/// whatever the model said.
pub fn apply_dictionary_lemma(s: &mut StructuredExplanation, hits: &[EntryHit]) {
    if let Some(lemma) = dictionary_lemma(hits) {
        lemma.clone_into(&mut s.lemma);
    }
}

/// FR-020 fallback text: the readable fields of the answer's JSON, one per line, or the
/// raw text when it is not JSON.
pub fn unstructured_text(raw: &str) -> String {
    let Some(m) = json_object(raw) else {
        let text = super::strip_think(raw).trim().to_owned();
        return if text.is_empty() {
            "(the model gave no answer)".into()
        } else {
            text
        };
    };
    let mut lines = Vec::new();
    let mut push = |s: &str| {
        let s = s.trim();
        if s.chars().filter(|c| c.is_alphabetic()).count() >= 2 {
            lines.push(s.to_owned());
        }
    };
    for key in super::grammar::KEYS {
        match m.get(key) {
            Some(Value::String(s)) => push(s),
            Some(Value::Array(items)) => {
                for item in items {
                    match item {
                        Value::String(s) => push(s),
                        Value::Object(o) => {
                            let src = o.get("source").and_then(Value::as_str).unwrap_or("");
                            let tr = o.get("translation").and_then(Value::as_str).unwrap_or("");
                            push(&format!("{src} — {tr}"));
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    if lines.is_empty() {
        "(the model gave no readable answer)".into()
    } else {
        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn senses_are_cleaned() {
        assert_eq!(
            clean_sense("1. (verb) to plan").as_deref(),
            Some("(verb) to plan")
        );
        assert_eq!(clean_sense("2) plan").as_deref(), Some("plan"));
        assert_eq!(clean_sense("book").as_deref(), Some("book"));
        assert_eq!(clean_sense(", "), None);
        assert_eq!(clean_sense(", {"), None);
        assert_eq!(clean_sense("{\"type\": \"verb\"}"), None);
        assert_eq!(
            clean_sense("书").as_deref(),
            None,
            "one letter is not enough"
        );
        assert_eq!(clean_sense("书本").as_deref(), Some("书本"));
    }

    #[test]
    fn validation_of_inputs() {
        assert!(validate("  ", None).is_err());
        assert!(validate(&"a".repeat(101), None).is_err());
        assert!(validate("книгами", Some(&"я".repeat(1001))).is_err());
        assert_eq!(
            validate(" книгами ", Some("  ")).unwrap(),
            ("книгами".to_owned(), None)
        );
    }

    #[test]
    fn truncation_keeps_char_boundaries() {
        assert_eq!(truncate_chars("книга", 3), "кни…");
        assert_eq!(truncate_chars("книга", 5), "книга");
    }

    #[test]
    fn body_round_trips() {
        let s = ExplanationBody::Structured(parse(
            r#"{"lemma": "книга", "pos": "noun", "pronunciation": "", "meaning_in_context": "",
                "senses": ["book"], "examples": [{"source": "a", "translation": "b"}], "notes": "n"}"#,
        ).unwrap());
        let u = ExplanationBody::Unstructured { text: "t".into() };
        for b in [s, u] {
            let json = serde_json::to_string(&b).unwrap();
            assert_eq!(serde_json::from_str::<ExplanationBody>(&json).unwrap(), b);
        }
    }

    #[test]
    fn body_serializes_with_structured_flag() {
        let u = ExplanationBody::Unstructured { text: "t".into() };
        assert_eq!(
            serde_json::to_value(&u).unwrap(),
            serde_json::json!({"structured": false, "text": "t"})
        );
    }
}
