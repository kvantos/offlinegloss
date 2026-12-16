//! Long sentences and paragraphs, and sentences that are hard to read.

use super::{Context, Raw};
use crate::write::Category;
use crate::write::text::{Block, BlockKind, Sentence};

/// How far above the limit of the text one sentence must be: a formula jumps a lot on
/// single sentences, and only long words should trigger it.
const GRADE_MARGIN: f32 = 6.0;
/// Below this many words a formula says little about one sentence.
const GRADE_MIN_WORDS: usize = 15;
const CLAUSES_MIN_WORDS: usize = 20;

pub fn check(cx: &Context, out: &mut Vec<Raw>) {
    let lim = cx.limits;
    let num = |n: usize| n.to_string();
    for (block, s) in cx.doc.sentences() {
        if block.kind == BlockKind::Heading {
            continue;
        }
        let n = s.len();
        let place = vec![s.span.clone()];
        let hard = if n > lim.hard_words as usize {
            Some(cx.lang.reason("hard_words", &[("n", &num(n))]))
        } else if n > CLAUSES_MIN_WORDS && clause_marks(cx, s) >= 3 {
            Some(cx.lang.reason("hard_clauses", &[]))
        } else if n >= GRADE_MIN_WORDS && s.grade() > lim.grade as f32 + GRADE_MARGIN {
            Some(cx.lang.reason("hard_grade", &[]))
        } else {
            None
        };
        if let Some(reason) = hard {
            out.push(Raw::new(
                Category::HardToRead,
                "hard_to_read",
                place.clone(),
                reason,
            ));
        }
        if n > lim.sentence_words as usize {
            let values = [("n", num(n)), ("limit", num(lim.sentence_words as usize))];
            let values = values.each_ref().map(|(k, v)| (*k, v.as_str()));
            out.push(Raw::new(
                Category::LongSentence,
                "long_sentence",
                place,
                cx.lang.reason("long_sentence", &values),
            ));
        }
    }
    let paragraphs = |b: &&Block| b.kind == BlockKind::Paragraph;
    // An email body that is one long paragraph is one problem: `long_body`.
    let body = lim.body_sentences as usize;
    if cx.email()
        && body > 0
        && cx.doc.blocks.iter().filter(paragraphs).count() == 1
        && cx
            .doc
            .blocks
            .iter()
            .find(paragraphs)
            .is_some_and(|b| b.sentences.len() > body)
    {
        return;
    }
    for b in &cx.doc.blocks {
        let n = b.sentences.len();
        if b.kind == BlockKind::Paragraph && n > lim.paragraph_sentences as usize {
            out.push(Raw::new(
                Category::LongSentence,
                "long_paragraph",
                vec![b.span.clone()],
                cx.lang.reason(
                    "long_paragraph",
                    &[
                        ("n", &num(n)),
                        ("limit", &num(lim.paragraph_sentences as usize)),
                    ],
                ),
            ));
        }
    }
}

/// Commas and linking words.
fn clause_marks(cx: &Context, s: &Sentence) -> usize {
    let text = cx.doc.text;
    let commas = s
        .words
        .windows(2)
        .filter(|w| text[w[0].span.end..w[1].span.start].contains(','))
        .count();
    let links = s
        .words
        .iter()
        .filter(|w| cx.lang.subordinators.contains(&w.lower))
        .count();
    commas + links
}
