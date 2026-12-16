//! Passive voice: a form of "be", up to two adverbs, a participle (research R2).

use super::{Context, Raw, adjacent};
use crate::write::Category;
use crate::write::text::{Word, WordKind};

pub fn check(cx: &Context, out: &mut Vec<Raw>) {
    for s in cx.sentences() {
        let w = &s.words;
        let mut i = 0;
        while i < w.len() {
            let Some(end) = passive_end(cx, w, i) else {
                i += 1;
                continue;
            };
            // "has been sent" starts at "has".
            let start = match i.checked_sub(1) {
                Some(p)
                    if matches!(w[i].lower.as_str(), "been")
                        && matches!(w[p].lower.as_str(), "has" | "have" | "had") =>
                {
                    p
                }
                _ => i,
            };
            let place = w[start].span.start..w[end].span.end;
            out.push(Raw::new(
                Category::Passive,
                "passive",
                vec![place],
                cx.lang.reason("passive", &[]),
            ));
            i = end + 1;
        }
    }
}

/// Index of the participle when a passive starts at word `i`.
fn passive_end(cx: &Context, w: &[Word], i: usize) -> Option<usize> {
    if !cx.lang.be.contains(&w[i].lower) {
        return None;
    }
    for j in i + 1..w.len().min(i + 4) {
        if !adjacent(cx.doc.text, &w[j - 1], &w[j]) {
            return None;
        }
        // "is used by", but not "is used to it".
        let used = w[j].lower == "used" && w.get(j + 1).is_none_or(|n| n.lower != "to");
        if used || is_participle(cx, &w[j]) {
            return Some(j);
        }
        let between = cx.lang.passive_between.contains(&w[j].lower) || w[j].lower.ends_with("ly");
        if !between {
            return None;
        }
    }
    None
}

fn is_participle(cx: &Context, w: &Word) -> bool {
    let l = w.lower.as_str();
    w.kind == WordKind::Word
        // "MIT-licensed", "well-known" describe a state.
        && !l.contains('-')
        && !cx.lang.states.contains(l)
        && !cx.lang.not_participles.contains(l)
        && (cx.lang.irregular_participles.contains(l) || l.len() > 4 && l.ends_with("ed"))
}
