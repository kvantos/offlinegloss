//! Paragraphs that are too long, with places where a new one could start. The only rule that
//! runs in every supported language (specs/011-text-structure FR-018).

use super::{Context, Raw};
use crate::structure::breaks::CHARS_PER_WORD;
use crate::write::Category;
use crate::write::text::{Block, BlockKind};

pub const RULE: &str = "long_paragraph";

/// An email body that is one long paragraph is one problem: `long_body`, if that is reported.
pub fn resolve_body(cx: &Context, found: &mut Vec<Raw>) {
    let paragraphs = |b: &&Block| b.kind == BlockKind::Paragraph;
    if cx.doc.blocks.iter().filter(paragraphs).count() == 1
        && found.iter().any(|f| f.rule == "long_body")
    {
        found.retain(|f| f.rule != RULE);
    }
}

pub fn check(cx: &Context, out: &mut Vec<Raw>) {
    let limit = cx.limits.paragraph();
    for p in cx.doc.long_paragraphs(limit) {
        // One finding for both limits; it names the one that was passed.
        let (reason, n, most) = if limit.sentences > 0 && p.size.sentences > limit.sentences {
            ("long_paragraph", p.size.sentences, limit.sentences)
        } else if p.spaces {
            ("long_paragraph_words", p.size.words as usize, limit.words)
        } else {
            let chars = |words: f32| (words * CHARS_PER_WORD).round() as usize;
            (
                "long_paragraph_chars",
                chars(p.size.words),
                chars(limit.words as f32),
            )
        };
        let values = [("n", n.to_string()), ("limit", most.to_string())];
        let mut raw = Raw::new(
            Category::LongSentence,
            RULE,
            vec![p.span],
            cx.lang
                .reason(reason, &values.each_ref().map(|(k, v)| (*k, v.as_str()))),
        );
        raw.breaks = p.breaks;
        out.push(raw);
    }
}
