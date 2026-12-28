//! English.

use super::{Function, KNOWN_SHARE, Language, Script, TopicUnit, Words};

pub(super) fn language() -> Language {
    Language {
        code: "en",
        name: "English",
        script: Script::Latin,
        other_letters: "",
        common_share: Some(KNOWN_SHARE),
        end_marks: ".?!…",
        tight_end_marks: "",
        space_between_sentences: true,
        space_between_lines: true,
        wrapped_line: 45,
        not_initials: "I",
        lower_goes_on: false,
        speech_dash: false,
        words: Words::from_json("en.json", include_str!("en.json")),
        topic_unit: TopicUnit::Endings(["ing", "ed", "es", "s", "ly"].map(str::to_owned).to_vec()),
        supports: &Function::ALL,
    }
}
