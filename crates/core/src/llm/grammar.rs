//! Output constraint for word explanations (research R8): a GBNF grammar for llama.cpp and
//! the equivalent JSON Schema for engines that take one (feature 003). Both are generated
//! from the same limits, with the keys in a fixed order.

use serde_json::{Value, json};

/// Senses: at least 1, at most this many.
pub const MAX_SENSES: usize = 4;
/// Examples: at most this many (none is allowed).
pub const MAX_EXAMPLES: usize = 2;
/// Every string field except `notes`.
pub const MAX_STRING_CHARS: usize = 200;
pub const MAX_NOTES_CHARS: usize = 300;

/// Keys of the explanation object, in the order the grammar requires.
pub const KEYS: [&str; 7] = [
    "lemma",
    "pos",
    "pronunciation",
    "meaning_in_context",
    "senses",
    "examples",
    "notes",
];

/// GBNF grammar for one explanation object; start symbol `root`.
pub fn explain_gbnf() -> String {
    let key = |k: &str| format!(r#""\"{k}\":" ws"#);
    format!(
        r#"root ::= "{{" ws {lemma} str1 "," ws {pos} str1 "," ws {pron} str "," ws {mic} str "," ws {senses} senses "," ws {examples} examples "," ws {notes} notes ws "}}"
senses ::= "[" ws str1 (ws "," ws str1){{0,{more_senses}}} ws "]"
examples ::= "[" ws "]" | "[" ws example (ws "," ws example){{0,{more_examples}}} ws "]"
example ::= "{{" ws "\"source\":" ws str1 "," ws "\"translation\":" ws str1 ws "}}"
str ::= "\"" char{{0,{max}}} "\""
str1 ::= "\"" char{{1,{max}}} "\""
notes ::= "\"" char{{0,{max_notes}}} "\""
char ::= [^"\\\x7F\x00-\x1F] | "\\" (["\\/bfnrt] | "u" [0-9a-fA-F]{{4}})
ws ::= [ \t\n]{{0,2}}
"#,
        lemma = key("lemma"),
        pos = key("pos"),
        pron = key("pronunciation"),
        mic = key("meaning_in_context"),
        senses = key("senses"),
        examples = key("examples"),
        notes = key("notes"),
        more_senses = MAX_SENSES - 1,
        more_examples = MAX_EXAMPLES - 1,
        max = MAX_STRING_CHARS,
        max_notes = MAX_NOTES_CHARS,
    )
}

/// The same constraint as JSON Schema (draft 2020-12).
pub fn explain_json_schema() -> Value {
    let s = |min: usize, max: usize| json!({"type": "string", "minLength": min, "maxLength": max});
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "type": "object",
        "additionalProperties": false,
        "required": KEYS,
        "properties": {
            "lemma": s(1, MAX_STRING_CHARS),
            "pos": s(1, MAX_STRING_CHARS),
            "pronunciation": s(0, MAX_STRING_CHARS),
            "meaning_in_context": s(0, MAX_STRING_CHARS),
            "senses": {
                "type": "array", "minItems": 1, "maxItems": MAX_SENSES,
                "items": s(1, MAX_STRING_CHARS),
            },
            "examples": {
                "type": "array", "minItems": 0, "maxItems": MAX_EXAMPLES,
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["source", "translation"],
                    "properties": {
                        "source": s(1, MAX_STRING_CHARS),
                        "translation": s(1, MAX_STRING_CHARS),
                    },
                },
            },
            "notes": s(0, MAX_NOTES_CHARS),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gbnf_snapshot() {
        insta::assert_snapshot!(explain_gbnf());
    }

    #[test]
    fn json_schema_snapshot() {
        insta::assert_snapshot!(serde_json::to_string_pretty(&explain_json_schema()).unwrap());
    }

    #[test]
    fn gbnf_keeps_key_order_and_limits() {
        let g = explain_gbnf();
        let pos: Vec<usize> = KEYS
            .iter()
            .map(|k| g.find(&format!(r#"\"{k}\":"#)).unwrap())
            .collect();
        assert!(pos.windows(2).all(|w| w[0] < w[1]), "keys out of order");
        assert!(g.contains("str1 (ws \",\" ws str1){0,3}"));
        assert!(g.contains("example (ws \",\" ws example){0,1}"));
        assert!(g.contains("char{0,200}") && g.contains("char{0,300}"));
        // Every rule used is defined.
        for rule in [
            "senses", "examples", "example", "str", "str1", "notes", "char", "ws",
        ] {
            assert!(g.contains(&format!("\n{rule} ::=")), "{rule}");
        }
    }

    #[test]
    fn schema_matches_limits() {
        let s = explain_json_schema();
        assert_eq!(s["required"], json!(KEYS));
        assert_eq!(s["properties"]["senses"]["maxItems"], MAX_SENSES);
        assert_eq!(s["properties"]["examples"]["maxItems"], MAX_EXAMPLES);
        assert_eq!(s["properties"]["notes"]["maxLength"], MAX_NOTES_CHARS);
    }
}
