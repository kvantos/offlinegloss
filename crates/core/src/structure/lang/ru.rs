//! Russian.

use super::{Function, Language, Script, TopicUnit, Words};

pub(super) fn language() -> Language {
    Language {
        code: "ru",
        name: "Russian",
        script: Script::Cyrillic,
        // Ukrainian and Belarusian. Bulgarian has no letter of its own (R7).
        other_letters: "іїєґў",
        common_share: None,
        end_marks: ".?!…",
        tight_end_marks: "",
        space_between_sentences: true,
        space_between_lines: true,
        wrapped_line: 45,
        not_initials: "Я",
        lower_goes_on: true,
        speech_dash: true,
        words: Words::from_json("ru.json", include_str!("ru.json")),
        topic_unit: TopicUnit::Prefix(5),
        supports: &Function::ALL,
    }
}
