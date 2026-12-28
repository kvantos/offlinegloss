//! Chinese.

use super::{Function, Language, Script, TopicUnit, Words};

pub(super) fn language() -> Language {
    Language {
        code: "zh",
        name: "Chinese",
        script: Script::Han,
        other_letters: "",
        common_share: None,
        end_marks: ".?!…",
        tight_end_marks: "。！？",
        space_between_sentences: false,
        space_between_lines: false,
        wrapped_line: 15,
        not_initials: "",
        lower_goes_on: false,
        speech_dash: false,
        words: Words::from_json("zh.json", include_str!("zh.json")),
        topic_unit: TopicUnit::Pairs,
        supports: &Function::ALL,
    }
}
