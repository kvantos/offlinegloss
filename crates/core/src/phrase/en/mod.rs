//! English word lists for the answer checks (data-model.md §2 checks 5–6; research R4, R5).

use super::Register;

/// Particles of phrasal verbs: "give up", "come up with".
pub const PARTICLES: &[&str] = &[
    "about", "across", "after", "ahead", "along", "apart", "around", "aside", "at", "away", "back",
    "by", "down", "for", "forward", "from", "in", "into", "of", "off", "on", "onto", "out", "over",
    "round", "through", "to", "together", "under", "up", "upon", "with", "without",
];

/// Stand-ins for an object in a dictionary headword or a model's answer: "put something off".
pub const PLACEHOLDERS: &[&str] = &[
    "something",
    "someone",
    "somebody",
    "sth",
    "sb",
    "one",
    "oneself",
];

/// Possessives a model writes where a dictionary has "one's" or "someone's":
/// "work my fingers to the bone" is listed as "work one's fingers to the bone".
pub const POSSESSIVES: &[&str] = &["my", "your", "his", "her", "its", "our", "their"];

/// Objects a model writes where a dictionary has "someone" or "something".
pub const OBJECTS: &[&str] = &["me", "you", "him", "her", "us", "them", "it"];

/// Words that do not make a run of words an expression on their own ("of the", "in a").
pub const FUNCTION_WORDS: &[&str] = &[
    "a", "an", "and", "are", "as", "at", "be", "but", "by", "for", "from", "if", "in", "is", "it",
    "of", "on", "or", "so", "that", "the", "this", "to", "was", "with",
];

/// Glosses of the English dictionary (Wiktionary) that tell no meaning start like this.
pub const NO_MEANING: &[&str] = &[
    "used other than",
    "alternative",
    "synonym of",
    "misspelling of",
    "see ",
];

/// Sense tags of the English dictionary that mean a register (as in the thesaurus build).
pub fn register_of_tag(tag: &str) -> Option<Register> {
    match tag {
        "informal" | "colloquial" | "slang" => Some(Register::Informal),
        "formal" => Some(Register::Formal),
        _ => None,
    }
}
