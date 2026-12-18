//! wiktextract (kaikki.org) JSONL converter. One JSON object per line; only
//! the fields used here are read, everything else is ignored.

use std::collections::HashSet;
use std::io::BufRead;

use offlinegloss_core::dict::ogdict::KeySpec;
use offlinegloss_core::dict::{Entry, EntryBody, Example, Sense};
use serde::Deserialize;

use crate::cedict::Converted;

#[derive(Debug, Deserialize)]
struct Record {
    word: Option<String>,
    lang_code: Option<String>,
    pos: Option<String>,
    #[serde(default)]
    forms: Vec<Form>,
    #[serde(default)]
    sounds: Vec<Sound>,
    #[serde(default)]
    senses: Vec<RawSense>,
}

#[derive(Debug, Deserialize)]
struct Form {
    form: String,
    #[serde(default)]
    tags: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct Sound {
    ipa: Option<String>,
    zh_pron: Option<String>,
    #[serde(default)]
    tags: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct RawSense {
    #[serde(default)]
    glosses: Vec<String>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    examples: Vec<RawExample>,
}

#[derive(Debug, Deserialize)]
struct RawExample {
    text: Option<String>,
    /// `example` or `quotation`; relation notes ("Holonym: …") have none.
    #[serde(rename = "type")]
    kind: Option<String>,
    translation: Option<String>,
    english: Option<String>,
}

/// Parts of speech that are not dictionary entries.
const SKIP_POS: &[&str] = &["soft-redirect", "romanization", "hard-redirect"];

/// Form tags that mark something other than an inflection of the headword.
pub(crate) const SKIP_FORM_TAGS: &[&str] = &[
    "canonical",
    "romanization",
    "table-tags",
    "inflection-template",
    "class",
    "diminutive",
    "augmentative",
    "pejorative",
    "endearing",
    "relational",
    "adjective",
    "hypocoristic",
    "Simplified-Chinese",
    "Traditional-Chinese",
    "Bopomofo",
    "transliteration",
];

/// At most this many examples per sense: entries stay readable in a terminal.
const MAX_EXAMPLES: usize = 3;
/// Literary quotations longer than this are left out.
const MAX_QUOTATION_CHARS: usize = 300;

/// Sense tags that are wiktextract bookkeeping, not useful to readers.
const DROP_SENSE_TAGS: &[&str] = &["no-gloss", "form-of", "alt-of"];

/// Maps wiktextract parts of speech to data-model.md `Entries.pos`.
fn normalize_pos(pos: &str) -> String {
    match pos {
        "adj" | "adjective" => "adj",
        "adv" | "adverb" => "adv",
        "pron" | "pronoun" => "pron",
        "num" | "numeral" => "num",
        "prep" | "preposition" | "postp" => "prep",
        "conj" | "conjunction" => "conj",
        "particle" => "particle",
        "phrase" | "proverb" | "idiom" => "phrase",
        "name" | "proper noun" => "proper noun",
        "intj" | "interjection" => "interj",
        other => other,
    }
    .to_owned()
}

/// Converts one JSONL line if it belongs to `lang_code`.
/// Returns `Ok(None)` for other languages and non-entries.
pub fn convert_line(line: &str, lang_code: &str) -> serde_json::Result<Option<Converted>> {
    let r: Record = serde_json::from_str(line)?;
    Ok(convert_record(r, lang_code))
}

fn convert_record(r: Record, lang_code: &str) -> Option<Converted> {
    if r.lang_code.as_deref() != Some(lang_code) {
        return None;
    }
    let word = r.word?.trim().to_owned();
    let pos = r.pos.as_deref().unwrap_or("");
    if word.is_empty() || SKIP_POS.contains(&pos) {
        return None;
    }

    let senses: Vec<Sense> = r
        .senses
        .iter()
        .filter_map(|s| {
            let gloss = s.glosses.last()?.trim();
            if gloss.is_empty() {
                return None;
            }
            Some(Sense {
                gloss: gloss.to_owned(),
                synonyms: vec![],
                tags: s
                    .tags
                    .iter()
                    .filter(|t| !DROP_SENSE_TAGS.contains(&t.as_str()))
                    .cloned()
                    .collect(),
                examples: s
                    .examples
                    .iter()
                    .filter(|e| match e.kind.as_deref() {
                        Some("example") => true,
                        Some("quotation") => e
                            .text
                            .as_deref()
                            .is_some_and(|t| t.chars().count() <= MAX_QUOTATION_CHARS),
                        _ => false,
                    })
                    .take(MAX_EXAMPLES)
                    .filter_map(|e| {
                        let text = e.text.as_deref()?.trim();
                        (!text.is_empty()).then(|| Example {
                            text: text.to_owned(),
                            translation: e.translation.clone().or_else(|| e.english.clone()),
                        })
                    })
                    .collect(),
            })
        })
        .collect();
    // Entries that only point to another entry ("genitive singular of X")
    // add nothing: X's own forms table already maps the form to X.
    let only_form_of = !r.senses.is_empty()
        && r.senses
            .iter()
            .all(|s| s.tags.iter().any(|t| t == "form-of"));
    if senses.is_empty() || only_form_of {
        return None;
    }

    let has_tag = |f: &Form, t: &str| f.tags.iter().any(|x| x == t);

    // Chinese: simplified headword, traditional variant (as CC-CEDICT).
    let simplified = r
        .forms
        .iter()
        .find(|f| has_tag(f, "Simplified-Chinese") && f.form != word)
        .map(|f| f.form.clone());
    let mut variants: Vec<String> = r
        .forms
        .iter()
        .filter(|f| has_tag(f, "Traditional-Chinese") && f.form != word)
        .map(|f| f.form.clone())
        .collect();
    let headword = match simplified {
        Some(s) => {
            variants.insert(0, word.clone());
            s
        }
        None => word.clone(),
    };
    variants.dedup();

    let pinyin = r.sounds.iter().find_map(|s| {
        let p = s.zh_pron.as_deref()?;
        let t = &s.tags;
        (t.iter().any(|x| x == "Mandarin") && t.iter().any(|x| x == "Pinyin"))
            .then(|| p.split(" (").next().unwrap_or(p).trim().to_owned())
    });
    let canonical = r
        .forms
        .iter()
        .find(|f| has_tag(f, "canonical") && f.form != word)
        .map(|f| f.form.clone());
    let ipa = r.sounds.iter().find_map(|s| s.ipa.clone());
    let pron = pinyin.clone().or(canonical).or(ipa);

    let mut keys = Vec::new();
    if let Some(p) = &pinyin {
        keys.push(KeySpec::pinyin(p.as_str()));
    }
    let mut seen = HashSet::new();
    for f in &r.forms {
        let form = f.form.trim();
        if form.is_empty()
            || form == "-"
            || form == word
            || f.tags.iter().any(|t| SKIP_FORM_TAGS.contains(&t.as_str()))
        {
            continue;
        }
        let tags = f.tags.join(" ");
        if seen.insert((form.to_owned(), tags.clone())) {
            keys.push(KeySpec::form(
                form,
                (!tags.is_empty()).then_some(tags.as_str()),
            ));
        }
    }

    let entry = Entry {
        headword,
        variants,
        pron,
        pos: (!pos.is_empty()).then(|| normalize_pos(pos)),
        body: EntryBody::Structured {
            senses,
            notes: None,
        },
    };
    Some((entry, keys))
}

/// Streams a JSONL file, passing entries for `lang_code` to `sink` in source
/// order. Malformed lines are counted and skipped.
pub fn convert(
    input: impl BufRead,
    lang_code: &str,
    mut sink: impl FnMut(Converted) -> anyhow::Result<()>,
) -> anyhow::Result<u64> {
    let mut bad = 0;
    for line in input.lines() {
        let line = line?;
        // Cheap pre-filter: most lines are for other languages.
        if !line.contains(&format!("\"lang_code\": \"{lang_code}\""))
            && !line.contains(&format!("\"lang_code\":\"{lang_code}\""))
        {
            continue;
        }
        match convert_line(&line, lang_code) {
            Ok(Some(c)) => sink(c)?,
            Ok(None) => {}
            Err(_) => bad += 1,
        }
    }
    Ok(bad)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn conv(v: serde_json::Value, lang: &str) -> Option<Converted> {
        convert_line(&v.to_string(), lang).unwrap()
    }

    #[test]
    fn russian_noun_with_forms() {
        let (e, keys) = conv(
            json!({
                "word": "книга", "lang_code": "ru", "pos": "noun",
                "forms": [
                    {"form": "кни́га", "tags": ["canonical", "feminine"]},
                    {"form": "kníga", "tags": ["romanization"]},
                    {"form": "кни́ги", "tags": ["genitive"]},
                    {"form": "кни́ги", "tags": ["nominative", "plural"]},
                    {"form": "кни́гами", "tags": ["instrumental", "plural"]},
                    {"form": "кни́жка", "tags": ["diminutive"]},
                    {"form": "no-table-tags", "tags": ["table-tags"]}
                ],
                "sounds": [{"ipa": "[ˈknʲiɡə]"}],
                "senses": [{"glosses": ["book"], "examples": [
                    {"text": "Я читаю книгу.", "english": "I am reading a book.", "type": "example"},
                    {"text": "Holonym: библиоте́ка"}]}]
            }),
            "ru",
        )
        .unwrap();
        assert_eq!(e.headword, "книга");
        assert_eq!(e.pron.as_deref(), Some("кни́га"));
        assert_eq!(e.pos.as_deref(), Some("noun"));
        let forms: Vec<(&str, Option<&str>)> = keys
            .iter()
            .map(|k| (k.text.as_str(), k.tags.as_deref()))
            .collect();
        assert_eq!(
            forms,
            [
                ("кни́ги", Some("genitive")),
                ("кни́ги", Some("nominative plural")),
                ("кни́гами", Some("instrumental plural"))
            ]
        );
        let EntryBody::Structured { senses, .. } = e.body else {
            panic!()
        };
        assert_eq!(
            senses[0].examples[0].translation.as_deref(),
            Some("I am reading a book.")
        );
    }

    #[test]
    fn chinese_traditional_headword_becomes_variant() {
        let (e, keys) = conv(
            json!({
                "word": "圖書館", "lang_code": "zh", "pos": "noun",
                "forms": [{"form": "图书馆", "tags": ["Simplified-Chinese"]}],
                "sounds": [
                    {"zh_pron": "túshūguǎn (tu²shu¹guan³)", "tags": ["Mandarin", "Pinyin"]},
                    {"zh_pron": "ㄊㄨˊ", "tags": ["Mandarin", "Bopomofo"]}
                ],
                "senses": [{"glosses": ["library"]}]
            }),
            "zh",
        )
        .unwrap();
        assert_eq!(e.headword, "图书馆");
        assert_eq!(e.variants, ["圖書館"]);
        assert_eq!(e.pron.as_deref(), Some("túshūguǎn"));
        assert_eq!(keys.len(), 1, "only the pinyin key: {keys:?}");
    }

    #[test]
    fn skips_redirects_other_languages_and_form_of() {
        let base = json!({"word": "x", "lang_code": "zh", "pos": "soft-redirect",
                          "senses": [{"glosses": ["y"]}]});
        assert!(conv(base, "zh").is_none());
        assert!(
            conv(
                json!({"word": "x", "lang_code": "en", "pos": "noun",
                            "senses": [{"glosses": ["y"]}]}),
                "ru"
            )
            .is_none()
        );
        assert!(conv(json!({"word": "книги", "lang_code": "ru", "pos": "noun",
                            "senses": [{"glosses": ["genitive singular of книга"], "tags": ["form-of"]}]}), "ru").is_none());
        assert!(
            conv(
                json!({"word": "x", "lang_code": "ru", "pos": "noun",
                            "senses": [{"tags": ["no-gloss"]}]}),
                "ru"
            )
            .is_none()
        );
    }

    #[test]
    fn last_gloss_and_pos_mapping() {
        let (e, _) = conv(
            json!({"word": "tan", "lang_code": "en", "pos": "adj",
                   "senses": [{"glosses": ["colour", "Of a light brown colour."], "tags": ["no-gloss", "rare"]}]}),
            "en",
        )
        .unwrap();
        assert_eq!(e.pos.as_deref(), Some("adj"));
        let EntryBody::Structured { senses, .. } = e.body else {
            panic!()
        };
        assert_eq!(senses[0].gloss, "Of a light brown colour.");
        assert_eq!(senses[0].tags, ["rare"]);
    }

    #[test]
    fn streaming_counts_bad_lines() {
        let input = format!(
            "{}\n{{\"lang_code\": \"ru\", broken\n{}\n",
            json!({"word": "a", "lang_code": "ru", "pos": "noun", "senses": [{"glosses": ["b"]}]}),
            json!({"word": "c", "lang_code": "en", "pos": "noun", "senses": [{"glosses": ["d"]}]}),
        );
        let mut n = 0;
        let bad = convert(input.as_bytes(), "ru", |_| {
            n += 1;
            Ok(())
        })
        .unwrap();
        assert_eq!((n, bad), (1, 1));
    }

    #[test]
    fn examples_are_limited() {
        let long = "x".repeat(400);
        let (e, _) = conv(
            json!({"word": "w", "lang_code": "en", "pos": "noun", "senses": [{"glosses": ["g"], "examples": [
                {"text": long, "type": "quotation"},
                {"text": "short quote", "type": "quotation"},
                {"text": "a", "type": "example"},
                {"text": "b", "type": "example"},
                {"text": "c", "type": "example"}
            ]}]}),
            "en",
        )
        .unwrap();
        let EntryBody::Structured { senses, .. } = e.body else {
            panic!()
        };
        let texts: Vec<&str> = senses[0].examples.iter().map(|x| x.text.as_str()).collect();
        assert_eq!(texts, ["short quote", "a", "b"]);
    }
}
