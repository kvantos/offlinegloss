//! Items of a list, and of a series in a sentence, should have the same form.

use super::{Context, Raw, like};
use crate::write::Category;
use crate::write::text::{Block, BlockKind, Sentence, WordKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Form {
    Gerund,
    Infinitive,
    Other,
}

pub fn check(cx: &Context, out: &mut Vec<Raw>) {
    for items in lists(&cx.doc.blocks) {
        let firsts: Vec<&Sentence> = items.iter().filter_map(|b| b.sentences.first()).collect();
        parallel(cx, &firsts, out);
        repeated_opening(cx, &firsts, out);
    }
    for s in cx.sentences() {
        series(cx, s, out);
    }
}

/// Runs of list items that follow each other.
fn lists(blocks: &[Block]) -> impl Iterator<Item = &[Block]> {
    blocks
        .chunk_by(|a, b| a.kind == BlockKind::ListItem && b.kind == BlockKind::ListItem)
        .filter(|g| g[0].kind == BlockKind::ListItem && g.len() > 1)
}

fn is_gerund(cx: &Context, lower: &str) -> bool {
    lower.len() > 4 && lower.ends_with("ing") && !cx.lang.not_gerunds.contains(lower)
}

fn form(cx: &Context, s: &Sentence) -> Form {
    let first = s.words[0].lower.as_str();
    if is_gerund(cx, first) {
        Form::Gerund
    } else if first == "to" && s.words.len() > 1 {
        Form::Infinitive
    } else {
        Form::Other
    }
}

fn parallel(cx: &Context, items: &[&Sentence], out: &mut Vec<Raw>) {
    let forms: Vec<Form> = items.iter().map(|s| form(cx, s)).collect();
    if forms.len() < 2 || forms.iter().all(|f| *f == forms[0]) {
        return;
    }
    // One "Streaming: …" among other items is a name, not a different form.
    let count = |f: Form| forms.iter().filter(|x| **x == f).count();
    let (gerunds, infinitives) = (count(Form::Gerund), count(Form::Infinitive));
    if (gerunds == 0 || infinitives == 0) && (gerunds + infinitives) * 2 < forms.len() {
        return;
    }
    let mut names: Vec<String> = Vec::new();
    for (s, f) in items.iter().zip(&forms) {
        let w = &cx.doc.text[s.words[0].span.clone()];
        let name = match (f, s.words.get(1)) {
            (Form::Infinitive, Some(n)) => format!("\"{w} {}\"", n.lower),
            _ => format!("\"{w}\""),
        };
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names.truncate(4);
    out.push(Raw::new(
        Category::Parallelism,
        "parallelism",
        items.iter().map(|s| s.span.clone()).collect(),
        cx.lang
            .reason("parallelism", &[("list", &names.join(", "))]),
    ));
}

/// Every one of at least three items starts with the same two or more words.
fn repeated_opening(cx: &Context, items: &[&Sentence], out: &mut Vec<Raw>) {
    if items.len() < 3 {
        return;
    }
    let shortest = items.iter().map(|s| s.words.len()).min().unwrap_or(0);
    let same = (0..shortest)
        .take_while(|&i| {
            items
                .iter()
                .all(|s| s.words[i].lower == items[0].words[i].lower)
        })
        .count();
    // Equal items, or only a first word in common, are not an opening.
    if same < 2 || same == shortest {
        return;
    }
    out.push(Raw::new(
        Category::Redundant,
        "repeated_opening",
        items
            .iter()
            .map(|s| s.words[0].span.start..s.words[same - 1].span.end)
            .collect(),
        cx.lang.reason("repeated_opening", &[]),
    ));
}

/// "running, swimming and to play"
fn series(cx: &Context, s: &Sentence, out: &mut Vec<Raw>) {
    let text = cx.doc.text;
    let comma = |i: usize| text[s.words[i].span.end..s.words[i + 1].span.start].contains(',');
    let gerund = |i: usize| s.words[i].kind == WordKind::Word && is_gerund(cx, &s.words[i].lower);
    for i in 0..s.words.len().saturating_sub(4) {
        if gerund(i)
            && comma(i)
            && gerund(i + 1)
            && matches!(s.words[i + 2].lower.as_str(), "and" | "or")
            && s.words[i + 3].lower == "to"
        {
            let verb = &s.words[i + 4];
            let place = s.words[i + 3].span.start..verb.span.end;
            out.push(
                Raw::new(
                    Category::Parallelism,
                    "parallelism",
                    vec![place],
                    cx.lang.reason("parallel_series", &[]),
                )
                .suggest([like("a", &gerund_of(&verb.lower))]),
            );
        }
    }
}

fn gerund_of(verb: &str) -> String {
    match verb.strip_suffix('e') {
        Some(stem) if !stem.ends_with(['e', 'i', 'o']) => format!("{stem}ing"),
        _ => format!("{verb}ing"),
    }
}
