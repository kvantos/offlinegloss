//! Findings about single words and phrases.

use super::{Context, Raw, find_phrase, like};
use crate::write::Category;
use crate::write::text::{BlockKind, Sentence, Span, WordKind};

pub fn check(cx: &Context, out: &mut Vec<Raw>) {
    for s in cx.sentences() {
        simpler(cx, s, out);
        filler(cx, s, out);
        vague(cx, s, out);
        redundant(cx, s, out);
        if cx.email() {
            harsh(cx, s, out);
        }
    }
    lowercase_start(cx, out);
    all_caps(cx, out);
    if cx.email() {
        exclamation(cx, out);
    }
}

fn replacements(cx: &Context, at: &Span, to: &[String]) -> Vec<String> {
    to.iter()
        .map(|t| like(&cx.doc.text[at.clone()], t))
        .collect()
}

fn simpler(cx: &Context, s: &Sentence, out: &mut Vec<Raw>) {
    for r in &cx.lang.simpler {
        for at in find_phrase(cx.doc.text, s, &r.from) {
            let reason = if r.from.contains(' ') {
                "simpler_phrase"
            } else {
                "simpler_word"
            };
            let to = replacements(cx, &at, &r.to);
            out.push(
                Raw::new(
                    Category::SimplerWord,
                    "simpler_word",
                    vec![at],
                    cx.lang.reason(reason, &[]),
                )
                .suggest(to),
            );
        }
    }
}

fn filler(cx: &Context, s: &Sentence, out: &mut Vec<Raw>) {
    let mut push = |at: Span, reason: &str| {
        out.push(Raw::new(
            Category::Filler,
            "filler",
            vec![at],
            cx.lang.reason(reason, &[]),
        ));
    };
    for f in &cx.lang.filler {
        for at in find_phrase(cx.doc.text, s, f) {
            push(at, "filler");
        }
    }
    for (i, w) in s.words.iter().enumerate() {
        let adverb = w.kind == WordKind::Word
            && w.lower.len() > 4
            && w.lower.ends_with("ly")
            && !w.lower.contains('-')
            && !cx.lang.not_adverbs.contains(&w.lower)
            && !cx.lang.filler.contains(&w.lower)
            && !cx.lang.vague.iter().any(|v| v.from == w.lower);
        // Inside a sentence a capital letter means a name.
        let name = i > 0 && cx.doc.text[w.span.clone()].starts_with(char::is_uppercase);
        if adverb && !name {
            push(w.span.clone(), "adverb");
        }
    }
}

fn vague(cx: &Context, s: &Sentence, out: &mut Vec<Raw>) {
    let has_number = s.words.iter().any(|w| w.kind == WordKind::Number);
    for v in &cx.lang.vague {
        if v.unless_number && has_number {
            continue;
        }
        for at in find_phrase(cx.doc.text, s, &v.from) {
            out.push(Raw::new(
                Category::Vague,
                "vague",
                vec![at],
                cx.lang.reason("vague", &[("ask", &v.ask)]),
            ));
        }
    }
}

fn redundant(cx: &Context, s: &Sentence, out: &mut Vec<Raw>) {
    for r in &cx.lang.redundant {
        for at in find_phrase(cx.doc.text, s, &r.from) {
            // "a total of 12 people"; without a figure the word has a meaning.
            let before_number = s
                .words
                .iter()
                .find(|w| w.span.start >= at.end)
                .is_some_and(|w| w.kind == WordKind::Number);
            if r.from.ends_with(" of") && !before_number {
                continue;
            }
            let to = replacements(cx, &at, &r.to);
            out.push(
                Raw::new(
                    Category::Redundant,
                    "redundant",
                    vec![at],
                    cx.lang.reason("redundant", &[]),
                )
                .suggest(to),
            );
        }
    }
}

fn harsh(cx: &Context, s: &Sentence, out: &mut Vec<Raw>) {
    for r in &cx.lang.harsh {
        for at in find_phrase(cx.doc.text, s, &r.from) {
            let next = s.words.iter().find(|w| w.span.start >= at.end);
            // "you must have seen it" is a guess, not an order.
            if r.from.ends_with("must") && next.is_some_and(|w| w.lower == "have") {
                continue;
            }
            let to = replacements(cx, &at, &r.to);
            out.push(
                Raw::new(
                    Category::Harsh,
                    "harsh",
                    vec![at],
                    cx.lang.reason("harsh", &[]),
                )
                .suggest(to),
            );
        }
    }
}

fn lowercase_start(cx: &Context, out: &mut Vec<Raw>) {
    for (n, b) in cx.doc.blocks.iter().enumerate() {
        if b.kind != BlockKind::Paragraph {
            continue;
        }
        // "…" / code or a list / "or run it by hand": the sentence goes on.
        let goes_on = n.checked_sub(1).is_some_and(|p| {
            matches!(
                cx.doc.blocks[p].kind,
                BlockKind::Code | BlockKind::ListItem | BlockKind::Quoted
            )
        });
        for (i, s) in b.sentences.iter().enumerate() {
            // A piece of a broken line is not a sentence of its own.
            let after_end = i == 0
                || cx.doc.text[..s.span.start]
                    .trim_end()
                    .ends_with(['.', '!', '?', '…', '"', '”', ')']);
            let w = &s.words[0];
            let word = &cx.doc.text[w.span.clone()];
            let lower = w.kind == WordKind::Word
                && word.starts_with(char::is_lowercase)
                // iPhone, eBay
                && !word.contains(char::is_uppercase)
                // "e.g." and a word after an opening sign such as "… and"
                && !word.contains('.')
                && cx.doc.text[s.span.start..w.span.start]
                    .chars()
                    .all(|c| matches!(c, '"' | '“' | '\'' | '‘' | '(' | '*' | '_'));
            if after_end && lower && !(i == 0 && goes_on) {
                out.push(
                    Raw::new(
                        Category::Mechanics,
                        "lowercase_start",
                        vec![w.span.clone()],
                        cx.lang.reason("lowercase_start", &[]),
                    )
                    .suggest([like("A", word)]),
                );
            }
        }
    }
}

/// All `!` of an email are one finding.
fn exclamation(cx: &Context, out: &mut Vec<Raw>) {
    let mut places: Vec<Span> = Vec::new();
    for s in cx.sentences() {
        let base = s.span.start;
        for (i, _) in cx.doc.text[s.span.clone()].match_indices('!') {
            let at = base + i;
            if s.words.iter().any(|w| w.span.contains(&at)) {
                continue;
            }
            match places.last_mut() {
                Some(p) if p.end == at => p.end += 1,
                _ => places.push(at..at + 1),
            }
        }
    }
    if !places.is_empty() {
        out.push(
            Raw::new(
                Category::Mechanics,
                "exclamation",
                places,
                cx.lang.reason("exclamation", &[]),
            )
            .suggest([".".to_owned()]),
        );
    }
}

/// Two or more words in capitals, or one that is written so for stress.
fn all_caps(cx: &Context, out: &mut Vec<Raw>) {
    let text = cx.doc.text;
    for s in cx.sentences() {
        let caps = |i: usize| {
            let w = &s.words[i];
            let t = &text[w.span.clone()];
            w.kind == WordKind::Word
                && t.chars().count() > 1
                && !t.contains('.')
                && t.chars().all(|c| !c.is_lowercase())
        };
        let mut i = 0;
        while i < s.words.len() {
            if !caps(i) {
                i += 1;
                continue;
            }
            let start = i;
            while i < s.words.len() && caps(i) {
                i += 1;
            }
            let run = &s.words[start..i];
            let word = |w: &crate::write::text::Word| &text[w.span.clone()];
            let shouting = run.iter().any(|w| cx.lang.emphasis.contains(word(w)))
                || run.len() > 1
                    && run.iter().filter(|w| word(w).chars().count() > 3).count() > 1
                    && !run
                        .iter()
                        .all(|w| cx.lang.known_abbreviations.contains(word(w)));
            if shouting {
                let place = run[0].span.start..run[run.len() - 1].span.end;
                out.push(Raw::new(
                    Category::Mechanics,
                    "all_caps",
                    vec![place],
                    cx.lang.reason("all_caps", &[]),
                ));
            }
        }
    }
}
