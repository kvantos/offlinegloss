//! Parts every email needs (FR-009): subject, greeting, closing, a short body.

use super::{Context, Raw};
use crate::write::Category;
use crate::write::text::BlockKind;

/// Longer subjects are cut on phones.
const SUBJECT_CHARS: usize = 50;

pub fn check(cx: &Context, out: &mut Vec<Raw>) {
    let has = |k: BlockKind| cx.doc.blocks.iter().any(|b| b.kind == k);
    let mut push = |rule: &'static str, places, values: &[(&str, &str)], add: &[&str]| {
        out.push(
            Raw::new(
                Category::Structure,
                rule,
                places,
                cx.lang.reason(rule, values),
            )
            .suggest(add.iter().map(|s| (*s).to_owned())),
        );
    };
    match cx.doc.blocks.iter().find(|b| b.kind == BlockKind::Subject) {
        None => push("no_subject", vec![], &[], &[]),
        Some(b) => {
            let subject = &cx.doc.text[b.span.clone()];
            let chars = subject.chars().count();
            let place = vec![b.span.clone()];
            // "Re: Budget" is about the budget.
            let topic = strip_prefixes(subject).to_lowercase();
            let topic = topic.trim_matches(|c: char| !c.is_alphanumeric());
            if subject.is_empty() {
                push("empty_subject", vec![], &[], &[]);
            } else if chars > SUBJECT_CHARS {
                push(
                    "long_subject",
                    place,
                    &[
                        ("n", &chars.to_string()),
                        ("limit", &SUBJECT_CHARS.to_string()),
                    ],
                    &[],
                );
            } else if topic.split_whitespace().count() < 2 || cx.lang.vague_subjects.contains(topic)
            {
                push("vague_subject", place, &[], &[]);
            }
        }
    }
    if !has(BlockKind::Greeting) {
        push("no_greeting", vec![], &[], &["Hi [name],", "Dear [name],"]);
    }
    if !has(BlockKind::Closing) {
        push(
            "no_closing",
            vec![],
            &[],
            &["Best regards,", "Kind regards,"],
        );
    }
    let body = cx
        .doc
        .sentences()
        .filter(|(b, _)| b.kind == BlockKind::Paragraph)
        .count();
    let limit = cx.limits.body_sentences as usize;
    if limit > 0 && body > limit {
        push(
            "long_body",
            vec![],
            &[("n", &body.to_string()), ("limit", &limit.to_string())],
            &[],
        );
    }
}

fn strip_prefixes(mut s: &str) -> &str {
    loop {
        s = s.trim_start();
        let lower = s.to_lowercase();
        match ["re:", "fw:", "fwd:", "aw:"]
            .iter()
            .find(|p| lower.starts_with(**p))
        {
            Some(p) => s = &s[p.len()..],
            None => return s,
        }
    }
}
