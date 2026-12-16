//! A checked text with numbered highlights, the table of findings and the summary
//! (specs/008-writing-assistant contracts/cli.md `write check`).

use offlinegloss_core::write::text::CharMap;
use offlinegloss_core::write::{Category, CheckResult, Finding};
use owo_colors::{AnsiColors, OwoColorize};

use super::Output;
use crate::cmd::display_width;

/// Columns of the table; the reason is wrapped.
const WIDTH: usize = 100;
const QUOTE_WIDTH: usize = 28;

fn color(c: Category) -> AnsiColors {
    match c {
        Category::LongSentence => AnsiColors::Yellow,
        Category::HardToRead
        | Category::Spelling
        | Category::MissingPart
        | Category::Tone
        | Category::Grammar => AnsiColors::Red,
        Category::SimplerWord => AnsiColors::Magenta,
        Category::Filler | Category::Passive | Category::Harsh => AnsiColors::Blue,
        _ => AnsiColors::Green,
    }
}

fn paint(out: &Output, s: &str, c: Category) -> String {
    if out.color {
        s.color(color(c)).to_string()
    } else {
        s.to_owned()
    }
}

/// `12` → `¹²`
fn superscript(n: usize) -> String {
    const DIGITS: [char; 10] = ['⁰', '¹', '²', '³', '⁴', '⁵', '⁶', '⁷', '⁸', '⁹'];
    n.to_string()
        .bytes()
        .map(|b| DIGITS[usize::from(b - b'0')])
        .collect()
}

/// The text without characters that would control the terminal.
fn visible(s: &str) -> String {
    s.chars()
        .filter(|c| *c == '\n' || *c == '\t' || !c.is_control())
        .collect()
}

/// The text with `[words¹]` around every place.
fn highlighted(out: &Output, text: &str, findings: &[Finding]) -> String {
    let map = CharMap::new(text);
    // (position, closes first, order): a longer place opens first and closes last.
    let mut marks: Vec<(usize, bool, usize, String)> = Vec::new();
    for (i, f) in findings.iter().enumerate() {
        for p in &f.places {
            let len = p.end - p.start;
            let (open, close) = ("[".to_owned(), format!("{}]", superscript(i + 1)));
            marks.push((
                map.byte_at(p.start),
                true,
                usize::MAX - len,
                paint(out, &open, f.category),
            ));
            marks.push((
                map.byte_at(p.end),
                false,
                len,
                paint(out, &close, f.category),
            ));
        }
    }
    marks.sort_by_key(|m| (m.0, m.1, m.2));
    let mut s = String::new();
    let mut at = 0;
    for (pos, _, _, mark) in marks {
        s.push_str(&visible(&text[at..pos]));
        s.push_str(&mark);
        at = pos;
    }
    s.push_str(&visible(&text[at..]));
    s
}

/// One line, cut at [`QUOTE_WIDTH`].
fn short(quote: &str) -> String {
    let line = quote.split_whitespace().collect::<Vec<_>>().join(" ");
    let line = visible(&line);
    if display_width(&line) <= QUOTE_WIDTH {
        return line;
    }
    let mut s = String::new();
    for c in line.chars() {
        if display_width(&s) + 2 > QUOTE_WIDTH {
            break;
        }
        s.push(c);
    }
    s.trim_end().to_owned() + "…"
}

fn wrap(s: &str, width: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    for w in s.split_whitespace() {
        let last = lines.last_mut().expect("never empty");
        if !last.is_empty() && display_width(last) + 1 + display_width(w) > width {
            lines.push(w.to_owned());
        } else {
            if !last.is_empty() {
                last.push(' ');
            }
            last.push_str(w);
        }
    }
    lines
}

fn pad(s: &str, width: usize) -> String {
    format!("{s}{}", " ".repeat(width.saturating_sub(display_width(s))))
}

fn table(out: &Output, findings: &[Finding]) -> String {
    let mut rows = Vec::new();
    for (i, f) in findings.iter().enumerate() {
        let (no, quote) = match f.places.as_slice() {
            [] => ("–".to_owned(), "(whole text)".to_owned()),
            [p] => ((i + 1).to_string(), short(&p.quote)),
            [p, rest @ ..] => (
                (i + 1).to_string(),
                format!("{} (+{})", short(&p.quote), rest.len()),
            ),
        };
        let mut why = f.reason.clone();
        if !f.suggestions.is_empty() {
            why.push_str(" → ");
            why.push_str(&f.suggestions.join(" / "));
        }
        rows.push((no, f.category, quote, visible(&why)));
    }
    let width = |min: usize, it: &mut dyn Iterator<Item = usize>| it.fold(min, usize::max);
    let no_w = width(2, &mut rows.iter().map(|r| display_width(&r.0)));
    let cat_w = width(8, &mut rows.iter().map(|r| r.1.as_str().len()));
    let quote_w = width(4, &mut rows.iter().map(|r| display_width(&r.2)));
    let left = no_w + cat_w + quote_w + 6;

    let head = format!(
        "{}  {}  {}  WHY",
        pad(" #", no_w),
        pad("CATEGORY", cat_w),
        pad("TEXT", quote_w)
    );
    let mut s = out.dim(&head) + "\n";
    for (no, category, quote, why) in rows {
        let no = format!("{}{no}", " ".repeat(no_w - display_width(&no)));
        let label = paint(out, &pad(&category.label(), cat_w), category);
        let mut lines = wrap(&why, WIDTH.saturating_sub(left).max(30)).into_iter();
        s.push_str(&format!(
            "{no}  {label}  {}  {}\n",
            pad(&quote, quote_w),
            lines.next().unwrap_or_default()
        ));
        for l in lines {
            s.push_str(&format!("{}{l}\n", " ".repeat(left)));
        }
    }
    s
}

fn count(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

fn duration(secs: u32) -> String {
    match secs {
        0..60 => format!("{secs} s"),
        _ => format!("{} min", secs.div_ceil(60)),
    }
}

fn summary(r: &CheckResult) -> String {
    let m = &r.summary;
    let mut parts = vec![
        count(r.findings.len(), "finding"),
        count(m.sentences, "sentence"),
        count(m.words, "word"),
        format!("grade {}", m.grade.round()),
        format!("reads in {}", duration(m.reading_secs)),
        format!("profile {}", r.profile.as_str()),
    ];
    if !m.off.is_empty() {
        let off: Vec<_> = m.off.iter().map(|c| c.label()).collect();
        parts.push(format!("off: {}", off.join(", ")));
    }
    parts.join(" · ")
}

/// Findings per category, most first.
fn per_category(r: &CheckResult) -> String {
    let mut v: Vec<_> = r.summary.by_category.iter().collect();
    v.sort_by_key(|(c, n)| (std::cmp::Reverse(**n), **c));
    v.iter()
        .map(|(c, n)| format!("{} {n}", c.label()))
        .collect::<Vec<_>>()
        .join(" · ")
}

pub fn render(out: &Output, text: &str, r: &CheckResult) -> String {
    let mut s = highlighted(out, text.trim_end(), &r.findings);
    s.push_str("\n\n");
    if r.findings.is_empty() {
        s.push_str("Nothing found.\n\n");
    } else {
        s.push_str(&table(out, &r.findings));
        s.push('\n');
    }
    s.push_str(&out.bold(&summary(r)));
    s.push('\n');
    if r.summary.by_category.len() > 1 {
        s.push_str(&out.dim(&per_category(r)));
        s.push('\n');
    }
    s
}
