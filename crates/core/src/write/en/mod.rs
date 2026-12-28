//! Everything the rules know about English: word lists, reasons and the parts of each
//! intent (FR-006). Another language is another [`LanguageRules`].
//!
//! The lists follow `docs/writing-assistant-inputs.md`. Vague wording, redundant words,
//! consistent formats and parallel items are based on IBCS® Standards 1.2
//! (www.ibcs.com, CC BY-SA 4.0), in our own words.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use serde::Deserialize;
use serde::de::DeserializeOwned;

use super::intent::Intent;
use crate::structure::Languages;

/// A word or phrase (lowercase) and what to use instead.
#[derive(Debug, Clone, Deserialize)]
pub struct Replacement {
    pub from: String,
    pub to: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Vague {
    pub from: String,
    /// What the reader would like to know: "give a date".
    pub ask: String,
    /// Not reported when the sentence has a figure.
    #[serde(default)]
    pub unless_number: bool,
}

/// One required part of an intent: what the model looks for, the reason shown when it is
/// missing, and phrases to use.
#[derive(Debug, Clone, Deserialize)]
pub struct PartText {
    pub description: String,
    pub missing: String,
    pub phrases: Vec<String>,
}

#[derive(Debug, Deserialize)]
pub struct LanguageRules {
    #[serde(skip)]
    pub simpler: Vec<Replacement>,
    #[serde(skip)]
    pub misspellings: HashMap<String, String>,
    #[serde(skip)]
    reasons: HashMap<String, String>,
    #[serde(skip)]
    intents: HashMap<Intent, HashMap<String, PartText>>,
    pub filler: Vec<String>,
    pub not_adverbs: HashSet<String>,
    pub vague: Vec<Vague>,
    pub harsh: Vec<Replacement>,
    pub emphasis: HashSet<String>,
    pub be: HashSet<String>,
    pub passive_between: HashSet<String>,
    pub irregular_participles: HashSet<String>,
    /// Participles that describe a state: "is interested".
    pub states: HashSet<String>,
    pub not_participles: HashSet<String>,
    pub subordinators: HashSet<String>,
    pub greetings: Vec<String>,
    pub closings: Vec<String>,
    pub known_abbreviations: HashSet<String>,
    pub vague_subjects: HashSet<String>,
    pub spelling_pairs: Vec<(String, String)>,
    pub not_gerunds: HashSet<String>,
    pub redundant: Vec<Replacement>,
    pub months: HashSet<String>,
    /// Words that ask for something, anywhere in a sentence.
    pub asks: Vec<String>,
    /// Verbs that ask for something at the start of a sentence.
    pub ask_verbs: HashSet<String>,
    /// Words that say nothing is needed from the reader.
    pub no_action: Vec<String>,
    /// Words that name a time without a figure.
    pub time_words: Vec<String>,
    /// Headings of sections that repeat the others on purpose.
    pub summary_headings: Vec<String>,
    pub contractions: HashSet<String>,
    pub contraction_endings: Vec<String>,
    pub formal_greetings: Vec<String>,
    pub formal_closings: Vec<String>,
    foreign_words: HashSet<String>,
}

fn json<T: DeserializeOwned>(name: &str, data: &str) -> T {
    serde_json::from_str(data).unwrap_or_else(|e| panic!("built-in {name}: {e}"))
}

/// The English rules.
pub fn rules() -> &'static LanguageRules {
    static RULES: OnceLock<LanguageRules> = OnceLock::new();
    RULES.get_or_init(|| {
        let mut r: LanguageRules = json("words.json", include_str!("words.json"));
        r.simpler = json("simpler.json", include_str!("simpler.json"));
        r.misspellings = json("misspellings.json", include_str!("misspellings.json"));
        r.reasons = json("reasons.json", include_str!("reasons.json"));
        r.intents = json("intents.json", include_str!("intents.json"));
        r
    })
}

/// They also tell initials from the end of a sentence, so they are kept with the language.
fn function_words() -> &'static HashSet<String> {
    static WORDS: OnceLock<&HashSet<String>> = OnceLock::new();
    WORDS.get_or_init(|| {
        let en = Languages::builtin().get("en").expect("a built-in language");
        &en.words.after_initial
    })
}

impl LanguageRules {
    /// The reason `key` with `{name}` replaced by its value.
    pub fn reason(&self, key: &str, values: &[(&str, &str)]) -> String {
        let mut s = self
            .reasons
            .get(key)
            .unwrap_or_else(|| panic!("no reason '{key}'"))
            .clone();
        for (name, value) in values {
            s = s.replace(&format!("{{{name}}}"), value);
        }
        s
    }

    pub fn part(&self, intent: Intent, part: &str) -> Option<&PartText> {
        self.intents.get(&intent)?.get(part)
    }

    /// A very common word, which is never a family name.
    pub fn is_function_word(&self, lower: &str) -> bool {
        function_words().contains(lower)
    }

    /// Whether a text in Latin letters is clearly not English: many words that are common
    /// in other languages and few that are common in English.
    pub fn is_other_language(&self, text: &str) -> bool {
        let words: Vec<String> = text
            .split(|c: char| !c.is_alphabetic() && c != '\'')
            .filter(|w| !w.is_empty())
            .map(str::to_lowercase)
            .collect();
        if words.len() < 5 {
            return false;
        }
        let count = |set: &HashSet<String>| words.iter().filter(|w| set.contains(*w)).count();
        let (english, foreign) = (count(function_words()), count(&self.foreign_words));
        foreign * 10 >= words.len() && foreign > english * 2
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_is_complete_and_lowercase() {
        let r = rules();
        for i in Intent::ALL {
            for p in i.parts() {
                let t = r.part(i, p).unwrap_or_else(|| panic!("{i:?} {p}"));
                assert!(t.phrases.len() <= 3 && !t.description.is_empty());
                assert!(t.missing.ends_with('.'));
            }
        }
        let from = r.simpler.iter().chain(&r.harsh).chain(&r.redundant);
        for e in from {
            assert_eq!(e.from, e.from.to_lowercase());
            assert!(e.to.len() <= 3, "{}", e.from);
        }
        assert!(r.misspellings.len() >= 150);
        for (bad, good) in &r.misspellings {
            assert!(!r.misspellings.contains_key(good), "{bad}");
        }
    }

    #[test]
    fn other_languages_are_recognized() {
        let r = rules();
        assert!(r.is_other_language("Wir haben die Zahlen nicht und der Bericht ist zu spät."));
        assert!(r.is_other_language("Nous avons les chiffres pour le rapport et la réunion."));
        assert!(!r.is_other_language("Please die the cloth in the red water and leave it on."));
        assert!(!r.is_other_language("Send figures today"));
    }
}
