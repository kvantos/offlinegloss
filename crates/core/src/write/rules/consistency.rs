//! One way to write dates, numbers and terms, and abbreviations the reader knows.

use std::collections::BTreeMap;

use super::{Context, Raw};
use crate::write::Category;
use crate::write::text::{Span, Word, WordKind, fold};

/// Uses of one way of writing, in the order of the text.
type Styles = BTreeMap<&'static str, Vec<Span>>;

pub fn check(cx: &Context, out: &mut Vec<Raw>) {
    dates(cx, out);
    numbers(cx, out);
    terms(cx, out);
    abbreviations(cx, out);
}

/// One finding for all places when more than one style is used.
fn mixed(cx: &Context, rule: &'static str, styles: Styles, out: &mut Vec<Raw>) {
    if styles.len() < 2 {
        return;
    }
    let mut places: Vec<Span> = styles.into_values().flatten().collect();
    places.sort_by_key(|p| p.start);
    let mut list: Vec<String> = Vec::new();
    for p in &places {
        let q = format!("\"{}\"", &cx.doc.text[p.clone()]);
        if !list.contains(&q) {
            list.push(q);
        }
    }
    list.truncate(4);
    out.push(Raw::new(
        Category::Consistency,
        rule,
        places,
        cx.lang.reason(rule, &[("list", &list.join(", "))]),
    ));
}

/// Digits only, with their lengths: `12/05/2026` → `[2, 2, 4]`.
fn groups(s: &str, sep: char) -> Option<Vec<usize>> {
    s.split(sep)
        .map(|g| (!g.is_empty() && g.bytes().all(|b| b.is_ascii_digit())).then_some(g.len()))
        .collect()
}

fn numeric_date(s: &str) -> Option<&'static str> {
    if groups(s, '-').is_some_and(|g| g == [4, 2, 2]) {
        return Some("iso");
    }
    for (sep, name) in [('/', "slash"), ('.', "dot")] {
        if let Some(g) = groups(s, sep)
            && g.len() == 3
            && g[0] <= 2
            && g[1] <= 2
            && matches!(g[2], 2 | 4)
        {
            return Some(name);
        }
    }
    None
}

/// `14`, `3rd`
fn is_day(w: &Word) -> bool {
    let n = w.lower.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    matches!(&w.lower[n.len()..], "" | "st" | "nd" | "rd" | "th")
        && n.parse::<u32>().is_ok_and(|d| (1..=31).contains(&d))
}

fn dates(cx: &Context, out: &mut Vec<Raw>) {
    let mut styles = Styles::new();
    for s in cx.sentences() {
        let month = |w: &Word| {
            cx.lang.months.contains(&w.lower)
                && cx.doc.text[w.span.clone()].starts_with(char::is_uppercase)
        };
        let mut used = None;
        for (i, w) in s.words.iter().enumerate() {
            if used == Some(i) {
                continue;
            }
            let next = s.words.get(i + 1);
            if let Some(style) = numeric_date(&w.lower) {
                styles.entry(style).or_default().push(w.span.clone());
            } else if is_day(w) && next.is_some_and(month) {
                let end = next.map_or(w.span.end, |n| n.span.end);
                styles
                    .entry("day month")
                    .or_default()
                    .push(w.span.start..end);
                // "14 May 12 people": the month is taken.
                used = Some(i + 1);
            } else if month(w) && next.is_some_and(is_day) {
                let end = next.map_or(w.span.end, |n| n.span.end);
                styles
                    .entry("month day")
                    .or_default()
                    .push(w.span.start..end);
            }
        }
    }
    mixed(cx, "date_format", styles, out);
}

fn numbers(cx: &Context, out: &mut Vec<Raw>) {
    let mut thousands = Styles::new();
    let mut decimals = Styles::new();
    for w in cx.sentences().flat_map(|s| &s.words) {
        let s = w.lower.as_str();
        if w.kind != WordKind::Number || numeric_date(s).is_some() {
            continue;
        }
        let grouped = |sep| {
            groups(s, sep)
                .is_some_and(|g| g.len() > 1 && g[0] <= 3 && g[1..].iter().all(|n| *n == 3))
        };
        let decimal = |sep| groups(s, sep).is_some_and(|g| g.len() == 2 && g[1] <= 2);
        let at = w.span.clone();
        if grouped(',') {
            thousands.entry("comma").or_default().push(at);
        } else if grouped('.') {
            thousands.entry("dot").or_default().push(at);
        } else if s.len() > 4 && s.bytes().all(|b| b.is_ascii_digit()) {
            thousands.entry("none").or_default().push(at);
        } else if decimal(',') {
            decimals.entry("comma").or_default().push(at);
        } else if decimal('.') {
            decimals.entry("dot").or_default().push(at);
        }
    }
    // "1.200" alone may be a decimal, and a long number alone may be an order number.
    let sure = thousands.contains_key("comma");
    if sure {
        mixed(cx, "number_format", thousands, out);
    }
    mixed(cx, "number_format", decimals, out);
}

/// `e-mail` and `email`, `organise` and `organize`, `colour` and `color`.
fn terms(cx: &Context, out: &mut Vec<Raw>) {
    // Key of the term → its spellings.
    let mut found: BTreeMap<String, BTreeMap<String, Vec<Span>>> = BTreeMap::new();
    for w in cx.sentences().flat_map(|s| &s.words) {
        if w.kind == WordKind::Word && w.lower.len() > 3 {
            found
                .entry(term_key(cx, &w.lower))
                .or_default()
                .entry(w.lower.clone())
                .or_default()
                .push(w.span.clone());
        }
    }
    let mut terms: Vec<_> = found.into_values().filter(|s| s.len() > 1).collect();
    terms.sort_by_key(|s| s.values().map(|p| p[0].start).min());
    for spellings in terms {
        let list: Vec<String> = spellings.keys().map(|k| format!("\"{k}\"")).collect();
        let mut places: Vec<Span> = spellings.into_values().flatten().collect();
        places.sort_by_key(|p| p.start);
        out.push(Raw::new(
            Category::Consistency,
            "term_spelling",
            places,
            cx.lang
                .reason("term_spelling", &[("list", &list.join(", "))]),
        ));
    }
}

/// The same for all spellings of a term.
fn term_key(cx: &Context, lower: &str) -> String {
    let joined = lower.replace('-', "");
    for (a, b) in &cx.lang.spelling_pairs {
        if let Some(rest) = joined.strip_prefix(a.as_str())
            && matches!(rest, "" | "s" | "ed" | "ing" | "al" | "ite" | "ites")
        {
            return format!("{b}{rest}");
        }
    }
    // -ise and -ize
    for e in ["e", "es", "ed", "ing", "ation", "ations"] {
        if let Some(stem) = joined.strip_suffix(e)
            && let Some(stem) = stem.strip_suffix("is")
            && stem.len() > 3
        {
            return format!("{stem}iz{e}");
        }
    }
    joined
}

/// Capital letters the text never explains.
fn abbreviations(cx: &Context, out: &mut Vec<Raw>) {
    let text = cx.doc.text;
    let mut found: Vec<(&str, Vec<Span>)> = Vec::new();
    for s in cx.sentences() {
        let caps = |w: &Word| {
            let t = &text[w.span.clone()];
            w.kind == WordKind::Word
                && (2..=6).contains(&t.chars().count())
                && t.chars().all(char::is_uppercase)
        };
        for (i, w) in s.words.iter().enumerate() {
            let alone = |j: Option<usize>| j.and_then(|j| s.words.get(j)).is_none_or(|w| !caps(w));
            // A row of words in capitals is shouting, not an abbreviation.
            if !caps(w) || !alone(i.checked_sub(1)) || !alone(Some(i + 1)) {
                continue;
            }
            let t = &text[w.span.clone()];
            if cx.lang.known_abbreviations.contains(t) || cx.lang.emphasis.contains(t) {
                continue;
            }
            match found.iter_mut().find(|(k, _)| *k == t) {
                Some((_, p)) => p.push(w.span.clone()),
                None => found.push((t, vec![w.span.clone()])),
            }
        }
    }
    for (word, places) in found {
        // "Service Level Quota (SLQ)" or "SLQ (service level quota)".
        let explained = text.contains(&format!("({word})")) || text.contains(&format!("{word} ("));
        // A plural or a lowercase use shows a word, not an abbreviation.
        if !explained && !text.split_whitespace().any(|w| w == fold(word)) {
            out.push(Raw::new(
                Category::Consistency,
                "abbreviation",
                places,
                cx.lang.reason("abbreviation", &[("word", word)]),
            ));
        }
    }
}
