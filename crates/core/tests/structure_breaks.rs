//! 011 US3: places for new paragraphs (T044, T045). The sources in `fixtures/structure` were
//! written for this project.

#[path = "common/damage.rs"]
#[allow(dead_code)]
mod damage;

use damage::Random;
use offlinegloss_core::structure::breaks::{Break, Limit, accept, propose};
use offlinegloss_core::structure::{Format, Languages, Reading, Structure};
use offlinegloss_core::write::WriteSettings;
use offlinegloss_core::write::eval::eval_set;
use offlinegloss_core::write::text::{breaks_of, structure_of};

const SOURCES: [(&str, &str); 3] = [
    ("en", include_str!("fixtures/structure/en.txt")),
    ("ru", include_str!("fixtures/structure/ru.txt")),
    ("zh", include_str!("fixtures/structure/zh.txt")),
];

fn source(lang: &str) -> Vec<&'static str> {
    let (_, s) = SOURCES.into_iter().find(|s| s.0 == lang).unwrap();
    s.split("\n\n").map(str::trim).collect()
}

/// The paragraphs as one block, and where they began, in characters.
fn joined(paragraphs: &[&str], lang: &str) -> (String, Vec<usize>) {
    let space = if lang == "zh" { "" } else { " " };
    let mut text = String::new();
    let mut starts = Vec::new();
    for p in paragraphs {
        if !text.is_empty() {
            text.push_str(space);
            starts.push(text.chars().count());
        }
        text.push_str(p);
    }
    (text, starts)
}

/// Starts of all sentences, in characters.
fn sentences(text: &str) -> Vec<usize> {
    Structure::of(text, Format::Plain, Languages::builtin())
        .blocks
        .iter()
        .flat_map(|b| &b.sentences)
        .map(|s| text[..s.start].chars().count())
        .collect()
}

fn breaks(text: &str) -> Vec<Break> {
    breaks_of(text, Format::Plain, &WriteSettings::default())
        .unwrap()
        .breaks
}

/// The breaks with a limit of the caller.
fn within(text: &str, format: Format, limit: Limit) -> Vec<Break> {
    let languages = Languages::builtin();
    let s = Structure::of(text, format, languages);
    let r = Reading {
        languages,
        whole: languages.recognise(text),
        format,
        limit,
    };
    propose(text, &s.blocks, &s.paragraphs, &r, limit)
}

/// Blocks of work texts whose paragraphs were joined: the reports of the evaluation set, and
/// the paragraphs of a report in the other languages in many orders.
fn work_blocks(lang: &str) -> Vec<Vec<String>> {
    if lang == "en" {
        return eval_set()
            .texts
            .iter()
            .map(|t| {
                let p = t.text.split("\n\n").map(str::trim).filter(|p| {
                    p.len() > 60
                        && p.starts_with(|c: char| c.is_alphabetic())
                        && p.ends_with(['.', '!', '?'])
                });
                p.map(|p| p.replace('\n', " ")).collect::<Vec<_>>()
            })
            .filter(|p| p.len() > 2)
            .collect();
    }
    let all: Vec<String> = match lang {
        "ru" => include_str!("fixtures/structure/work-ru.txt"),
        _ => include_str!("fixtures/structure/work-zh.txt"),
    }
    .split("\n\n")
    .map(|p| p.trim().to_owned())
    .collect();
    let mut rng = Random::new(11);
    (0..80)
        .map(|_| {
            let mut p = all.clone();
            for i in (1..p.len()).rev() {
                p.swap(i, rng.below(i + 1));
            }
            p.truncate(6 + rng.below(p.len() - 5));
            p
        })
        .collect()
}

/// T044, SC-006: of the proposed breaks at least 35 % are exactly original ones, and at least
/// 1.4 times as many as of the same number of evenly spaced breaks.
#[test]
fn breaks_are_found_again() {
    let mut wrong = Vec::new();
    for (lang, _) in SOURCES {
        let (mut proposed, mut hits, mut even) = (0, 0, 0);
        for p in work_blocks(lang) {
            let p: Vec<&str> = p.iter().map(String::as_str).collect();
            let (text, starts) = joined(&p, lang);
            let s = sentences(&text);
            let found = breaks(&text);
            proposed += found.len();
            hits += found.iter().filter(|b| starts.contains(&b.at)).count();
            let step = s.len() as f64 / (found.len() + 1) as f64;
            even += (1..=found.len())
                .filter(|i| starts.contains(&s[(step * *i as f64).round() as usize]))
                .count();
        }
        let share = |n: usize| 100.0 * n as f64 / proposed as f64;
        println!(
            "{lang}: {proposed} proposed, {:.1} % exact, evenly spaced {:.1} %",
            share(hits),
            share(even)
        );
        let good = share(hits) >= 35.0 && hits as f64 >= 1.4 * even as f64;
        if proposed < 200 || !good {
            wrong.push(lang);
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// Two topics in one paragraph: the break is where the second one begins.
#[test]
fn the_reason_names_words_of_one_side() {
    let text = "The lens of the camera is made of glass. A good lens gives a sharp picture. \
        The focus of the lens is set by hand. Without focus the picture stays grey. \
        The developer must be fresh. Pour the developer into a clean bath. \
        The bath should be warm. An old developer makes the bath brown.";
    let b = within(text, Format::Plain, Limit::EMAIL);
    assert_eq!(b.len(), 1);
    assert_eq!((b[0].id.as_str(), b[0].paragraph), ("b1", 1));
    assert_eq!(b[0].quote, "The developer must be fresh.");
    assert_eq!(b[0].before, ["lens", "picture", "focus"]);
    assert_eq!(b[0].after, ["developer", "bath"]);
    assert_eq!(
        b[0].reason,
        "The text turns from “lens, picture, focus” to “developer, bath”."
    );
    // In every text: more than once on its side, and not on the other one.
    for (lang, _) in SOURCES {
        let (text, _) = joined(&source(lang), lang);
        let chars: Vec<char> = text.chars().collect();
        let found = breaks(&text);
        let mut named = 0;
        for (i, b) in found.iter().enumerate() {
            let from = if i == 0 { 0 } else { found[i - 1].at };
            let to = found.get(i + 1).map_or(chars.len(), |b| b.at);
            let old: String = chars[from..b.at].iter().collect::<String>().to_lowercase();
            let new: String = chars[b.at..to].iter().collect::<String>().to_lowercase();
            for (words, own, other) in [(&b.before, &old, &new), (&b.after, &new, &old)] {
                assert!(words.len() <= 3);
                for w in words {
                    named += 1;
                    let w = w.to_lowercase();
                    assert!(own.contains(&w), "{lang}: {w}");
                    let whole = |s: &str| {
                        if lang == "zh" {
                            s.contains(&w)
                        } else {
                            s.split(|c: char| !c.is_alphabetic()).any(|x| x == w)
                        }
                    };
                    assert!(!whole(other), "{lang}: {w} is on both sides");
                    assert!(b.reason.contains(&w) || b.reason.to_lowercase().contains(&w));
                }
            }
            assert!(!b.reason.is_empty());
        }
        assert!(named > found.len(), "{lang}: {named} words");
    }
}

#[test]
fn every_break_is_at_a_sentence_and_not_too_near_to_another() {
    for (lang, _) in SOURCES {
        let (text, _) = joined(&source(lang), lang);
        let s = sentences(&text);
        for limit in [Limit::EMAIL, Limit::OTHER] {
            let found = within(&text, Format::Plain, limit);
            // At least as many as the block needs: one paragraph for five sentences.
            assert!(found.len() + 1 >= s.len().div_ceil(5), "{lang}");
            let mut at: Vec<usize> = found
                .iter()
                .map(|b| s.iter().position(|x| *x == b.at).expect("a sentence start"))
                .collect();
            at.insert(0, 0);
            at.push(s.len());
            for w in at.windows(2) {
                let n = w[1] - w[0];
                assert!(n >= 2, "{lang}: {at:?}");
                // No part passes the limit, if it could be divided.
                assert!(
                    limit.sentences == 0 || n <= limit.sentences,
                    "{lang}: {at:?}"
                );
            }
            let ids: Vec<_> = (1..=found.len()).map(|i| format!("b{i}")).collect();
            assert!(found.iter().map(|b| &b.id).eq(&ids));
        }
    }
}

/// The limits: five sentences only in emails, 200 words (350 Chinese characters) elsewhere.
#[test]
fn only_solid_and_overlong_paragraphs_get_breaks() {
    let short = "We met in the town hall. ";
    // 12 short sentences: many, but few words.
    assert_eq!(breaks(&short.repeat(12)), []);
    let mail = |n: usize| format!("Subject: Hall\n\nHi Anna,\n\n{}", short.repeat(n));
    assert_eq!(breaks(&mail(5)), []);
    assert_eq!(breaks(&mail(6)).len(), 1);
    let sentence = |n: usize| format!("We {}. ", vec!["there"; n - 1].join(" "));
    let document = |last: usize| sentence(40).repeat(4) + &sentence(last);
    assert_eq!(breaks(&document(40)), []);
    assert_eq!(breaks(&document(41)).len(), 1);
    let han = |n: usize| "我们在城里".repeat(n / 5) + "。";
    let zh = |last: usize| han(70).repeat(4) + &han(last);
    assert_eq!(breaks(&zh(70)), []);
    assert_eq!(breaks(&zh(75)).len(), 1);
    // Fewer than four sentences leave no place.
    assert_eq!(breaks(&sentence(90).repeat(3)), []);
    // Lists, quotations and code are left alone.
    let long = short.repeat(50);
    for t in [
        format!("- {long}\n- {long}"),
        format!("> {long}"),
        format!("The code:\n\n```\n{long}\n```"),
    ] {
        assert_eq!(
            breaks_of(&t, Format::Markdown, &WriteSettings::default())
                .unwrap()
                .breaks,
            [],
            "{t}"
        );
    }
}

/// A line that would become a list item or a heading does not begin a paragraph.
#[test]
fn a_new_paragraph_stays_a_paragraph() {
    let mut text = String::new();
    for i in 1..=12 {
        text.push_str(&format!(
            "We counted the boats of the harbour in week {i}. {i}. Number of boats that we saw \
             in the harbour on that day of the year. "
        ));
    }
    let found = within(&text, Format::Markdown, Limit::EMAIL);
    let saved = accept(&text, &found.iter().map(|b| b.at).collect::<Vec<_>>());
    let s = Structure::of(&saved, Format::Markdown, Languages::builtin());
    assert_eq!(s.paragraphs.len(), found.len() + 1);
    assert!(
        s.blocks
            .iter()
            .all(|b| b.kind == offlinegloss_core::structure::BlockKind::Paragraph),
        "{saved}"
    );
}

/// The end of a text that stops in the middle of a sentence does not become a heading.
#[test]
fn the_last_words_stay_in_a_paragraph() {
    for (lang, _) in SOURCES {
        let (one, _) = joined(&source(lang), lang);
        let all: Vec<char> = one.chars().collect();
        for cut in 1..60 {
            let text: String = all[..all.len() - cut * 3].iter().collect();
            let found = breaks(&text);
            let saved = accept(&text, &found.iter().map(|b| b.at).collect::<Vec<_>>());
            let s = structure_of(&saved, Format::Plain).unwrap();
            assert_eq!((s.paragraphs.len(), s.headings.len()), (found.len() + 1, 0));
        }
    }
}

/// `text` with line breaks at a margin instead of spaces.
fn wrapped(text: &str, width: usize) -> String {
    let mut out = String::new();
    let mut line = 0;
    for w in text.split(' ') {
        let n = w.chars().count();
        if line > 0 && line + n + 1 > width {
            out.push('\n');
            line = 0;
        } else if line > 0 {
            out.push(' ');
            line += 1;
        }
        out.push_str(w);
        line += n;
    }
    out
}

/// Accepting puts one blank line in and changes nothing else; then nothing is proposed.
#[test]
fn accepting_puts_a_blank_line_and_nothing_else() {
    let bare = |s: &str| s.split_whitespace().collect::<String>();
    for (lang, _) in SOURCES {
        let (one, _) = joined(&source(lang), lang);
        for text in [one.clone(), wrapped(&one, 70), format!("{one}\r\n")] {
            let found = breaks(&text);
            assert!(found.len() > 3);
            // One of them: the text before and after it is the same.
            let b = &found[1];
            let chars: Vec<char> = text.chars().collect();
            let (old, new): (String, String) = (
                chars[..b.at].iter().collect(),
                chars[b.at..].iter().collect(),
            );
            let line = if text.contains('\r') {
                "\r\n\r\n"
            } else {
                "\n\n"
            };
            assert_eq!(
                accept(&text, &[b.at]),
                format!("{}{line}{new}", old.trim_end())
            );
            assert_eq!(accept(&text, &[]), text);
            // All of them.
            let at: Vec<usize> = found.iter().map(|b| b.at).collect();
            let all = accept(&text, &at);
            assert_eq!(bare(&all), bare(&text));
            assert_eq!(all.matches(line).count(), at.len());
            assert_eq!(breaks(&all), [], "{lang}");
        }
    }
}

/// FR-001, US3.4: a solid block is read in the paragraphs that are proposed; when they are
/// saved, they are the same and real.
#[test]
fn saved_breaks_are_the_assumed_paragraphs() {
    for (lang, _) in SOURCES {
        let (one, _) = joined(&source(lang), lang);
        let text = format!("# Notes\n\n{one}\n\n# End\n\n{}", source(lang)[0]);
        let of = |t: &str| structure_of(t, Format::Markdown).unwrap().paragraphs;
        let assumed = of(&text);
        let found = breaks_of(&text, Format::Markdown, &WriteSettings::default())
            .unwrap()
            .breaks;
        assert_eq!(assumed.len(), found.len() + 2, "{lang}");
        let (last, block) = assumed.split_last().unwrap();
        assert!(block.iter().all(|p| p.assumed) && !last.assumed);
        for (b, p) in found.iter().zip(&block[1..]) {
            assert_eq!((b.at, b.paragraph + 1), (p.start, p.number));
        }
        let at: Vec<usize> = found.iter().map(|b| b.at).collect();
        let real = of(&accept(&text, &at));
        assert!(real.iter().all(|p| !p.assumed));
        let seen = |all: &[offlinegloss_core::api::ParagraphInfo]| -> Vec<_> {
            all.iter()
                .map(|p| (p.number, p.chars, p.sentences, p.first_words.clone()))
                .collect()
        };
        assert_eq!(seen(&assumed), seen(&real), "{lang}");
    }
}

#[test]
fn texts_without_breaks_and_without_a_language() {
    assert!(breaks_of(" \n", Format::Plain, &WriteSettings::default()).is_err());
    let e = breaks_of(
        "Das ist ein Text und er ist nicht auf Englisch geschrieben.",
        Format::Plain,
        &WriteSettings::default(),
    );
    assert!(e.unwrap_err().to_string().contains("supported are"));
}
