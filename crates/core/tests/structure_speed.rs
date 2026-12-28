//! 011 SC-008: structure, repair and breaks of the longest allowed text take under two seconds in
//! every language. Release mode only:
//! `cargo test --release -p offlinegloss-core --test structure_speed -- --ignored --nocapture`.

#[path = "common/damage.rs"]
#[allow(dead_code)]
mod damage;

use std::time::{Duration, Instant};

use damage::{Kept, damage};
use offlinegloss_core::structure::repair::Repair;
use offlinegloss_core::structure::{Format, Languages, MAX_CHARS};
use offlinegloss_core::write::WriteSettings;
use offlinegloss_core::write::text::{breaks_of, structure_of};

const SOURCES: [(&str, &str); 3] = [
    ("en", include_str!("fixtures/structure/en.txt")),
    ("ru", include_str!("fixtures/structure/ru.txt")),
    ("zh", include_str!("fixtures/structure/zh.txt")),
];

/// `part` again and again, up to the longest allowed text.
fn longest(part: &str) -> String {
    let text: String = part.chars().cycle().take(MAX_CHARS).collect();
    assert_eq!(text.chars().count(), MAX_CHARS);
    text
}

fn within_two_seconds(what: &str, run: impl FnOnce()) {
    let started = Instant::now();
    run();
    let took = started.elapsed();
    println!("{what}: {:.2} s", took.as_secs_f32());
    assert!(took < Duration::from_secs(2), "{what}: {took:?}");
}

#[test]
#[ignore = "timing; run in release mode"]
fn a_hundred_thousand_characters_in_two_seconds() {
    for (lang, source) in SOURCES {
        let paragraphs: Vec<&str> = source.split("\n\n").map(str::trim).collect();
        let space = if lang == "zh" { "" } else { " " };
        let first = &source[..source.find(['.', '。']).unwrap()];
        let short: String = first.chars().take(6).collect();
        let stop = if lang == "zh" { "。" } else { ". " };
        for (name, text) in [
            ("with paragraphs", longest(&format!("{source}\n\n"))),
            // One paragraph: the most places to compare.
            ("one block", longest(&(paragraphs.join(space) + space))),
            // The most sentences: here the search was once quadratic.
            (
                "tiny sentences",
                longest(&format!("{}{stop}", short.trim())),
            ),
        ] {
            within_two_seconds(&format!("{lang}, {name}, structure"), || {
                structure_of(&text, Format::Plain).unwrap();
            });
            within_two_seconds(&format!("{lang}, {name}, breaks"), || {
                breaks_of(&text, Format::Plain, &WriteSettings::default()).unwrap();
            });
        }
        let (width, spaces) = if lang == "zh" {
            (30, false)
        } else {
            (60, true)
        };
        let raw = damage(&paragraphs.repeat(40), 5, width, Kept::BlankLines, spaces);
        let raw = longest(&raw.text);
        within_two_seconds(&format!("{lang}, raw text, repair"), || {
            Repair::of(&raw, Format::Plain, Languages::builtin(), None)
                .unwrap()
                .result(&[])
                .unwrap();
        });
    }
}
