//! A checked text with numbered highlights, the table of findings and the summary
//! (specs/008-writing-assistant contracts/cli.md `write check`).

use offlinegloss_core::structure::{Languages, Paragraph, ParagraphKind};
use offlinegloss_core::write::text::CharMap;
use offlinegloss_core::write::{Category, CheckResult, Finding, MainMessage, Place};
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
pub fn visible(s: &str) -> String {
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

/// `“Costs” · paragraph 7 “The busiest month …”`; `None` in a text of one paragraph.
fn place_line(f: &Finding, paragraphs: &[Paragraph]) -> Option<String> {
    let mut parts = Vec::new();
    // The reason already names the section of findings that have one.
    if let Some(h) = f.heading.as_ref().filter(|_| f.section.is_none()) {
        let h = h.split_whitespace().collect::<Vec<_>>().join(" ");
        parts.push(format!("“{}”", visible(&h)));
    }
    if let Some(n) = f.paragraph {
        let p = paragraphs.get(n.wrapping_sub(1));
        let first = p.map(|p| format!(" “{}”", visible(&p.beginning())));
        parts.push(format!("paragraph {n}{}", first.unwrap_or_default()));
    }
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// Rows of a table: number, category, quote, reason and place.
struct Rows(Vec<(String, Category, String, String, Option<String>)>);

/// Column widths.
#[derive(Clone, Copy)]
struct Widths {
    no: usize,
    category: usize,
    quote: usize,
}

impl Rows {
    /// `first`: the number of the first finding.
    fn of(findings: &[Finding], first: usize, paragraphs: &[Paragraph]) -> Self {
        let row = |(i, f): (usize, &Finding)| {
            let (no, quote) = match f.places.as_slice() {
                [] => ("–".to_owned(), "(whole text)".to_owned()),
                [p] => ((i + first).to_string(), short(&p.quote)),
                [p, rest @ ..] => (
                    (i + first).to_string(),
                    format!("{} (+{})", short(&p.quote), rest.len()),
                ),
            };
            let mut why = f.reason.clone();
            if let Some(b) = f.breaks.first() {
                why.push_str(&format!(" {}", b.advice()));
            }
            if !f.suggestions.is_empty() {
                why.push_str(" → ");
                why.push_str(&f.suggestions.join(" / "));
            }
            if f.hidden {
                why.insert_str(0, "(hidden) ");
            }
            (
                no,
                f.category,
                quote,
                visible(&why),
                place_line(f, paragraphs),
            )
        };
        Self(findings.iter().enumerate().map(row).collect())
    }

    fn widths(&self) -> Widths {
        let max = |min: usize, it: &mut dyn Iterator<Item = usize>| it.fold(min, usize::max);
        Widths {
            no: max(2, &mut self.0.iter().map(|r| display_width(&r.0))),
            category: max(8, &mut self.0.iter().map(|r| r.1.as_str().len())),
            quote: max(4, &mut self.0.iter().map(|r| display_width(&r.2))),
        }
    }

    fn render(&self, out: &Output, w: Widths) -> String {
        let left = w.no + w.category + w.quote + 6;
        let mut s = String::new();
        for (no, category, quote, why, place) in &self.0 {
            let no = format!("{}{no}", " ".repeat(w.no.saturating_sub(display_width(no))));
            let label = paint(out, &pad(&category.label(), w.category), *category);
            let mut lines = wrap(why, WIDTH.saturating_sub(left).max(30)).into_iter();
            s.push_str(&format!(
                "{no}  {label}  {}  {}\n",
                pad(quote, w.quote),
                lines.next().unwrap_or_default()
            ));
            for l in lines {
                s.push_str(&format!("{}{l}\n", " ".repeat(left)));
            }
            for l in place
                .iter()
                .flat_map(|p| wrap(p, WIDTH.saturating_sub(left).max(30)))
            {
                s.push_str(&format!("{}{}\n", " ".repeat(left), out.dim(&l)));
            }
        }
        s
    }
}

fn table(out: &Output, findings: &[Finding], paragraphs: &[Paragraph]) -> String {
    let rows = Rows::of(findings, 1, paragraphs);
    let w = rows.widths();
    let head = format!(
        "{}  {}  {}  WHY",
        pad(" #", w.no),
        pad("CATEGORY", w.category),
        pad("TEXT", w.quote)
    );
    out.dim(&head) + "\n" + &rows.render(out, w)
}

/// One finding of a review: its sentence with the place marked, the reason and the numbered
/// `choices`. `left`: how many findings follow.
pub fn card(
    out: &Output,
    f: &Finding,
    sentence: Option<&Place>,
    choices: &[String],
    left: usize,
    paragraphs: &[Paragraph],
) -> String {
    let mut head = paint(out, &f.category.label(), f.category);
    if f.hidden {
        head.push_str(" (hidden)");
    }
    if left > 0 {
        head.push_str(&out.dim(&format!(" · {left} more")));
    }
    let mut s = format!("\n{head}\n");
    let mut lines = |text: &str, indent: &str| {
        for l in wrap(text, WIDTH - indent.len()) {
            s.push_str(&format!("{indent}{l}\n"));
        }
    };
    if let (Some(p), Some(sentence)) = (f.places.first(), sentence) {
        let chars: Vec<char> = sentence.quote.chars().collect();
        let (a, b) = (p.start - sentence.start, p.end - sentence.start);
        let part = |r: &[char]| visible(&r.iter().collect::<String>());
        lines(
            &format!(
                "{}{}{}{}{}",
                part(&chars[..a]),
                paint(out, "[", f.category),
                part(&chars[a..b]),
                paint(out, "]", f.category),
                part(&chars[b..])
            ),
            "  ",
        );
    }
    lines(&visible(&f.reason), "  ");
    if let Some(p) = place_line(f, paragraphs) {
        lines(&p, "  ");
    }
    if f.places.is_empty() && !f.suggestions.is_empty() {
        lines(
            &format!("For example: {}", visible(&f.suggestions.join(" / "))),
            "  ",
        );
    }
    for (i, c) in choices.iter().enumerate() {
        lines(&format!("{}) {}", i + 1, visible(c)), "  ");
    }
    s
}

/// Findings of one finished model request. Nothing is known about those that follow, so the
/// columns have fixed widths; numbers go on after the `before` findings shown so far.
pub fn rows(out: &Output, findings: &[Finding], before: usize, paragraphs: &[Paragraph]) -> String {
    let w = Widths {
        no: 2,
        category: Category::MissingPart.as_str().len(),
        quote: QUOTE_WIDTH,
    };
    Rows::of(findings, before + 1, paragraphs).render(out, w)
}

pub fn main_message(m: &MainMessage) -> String {
    let quote = m.quote.split_whitespace().collect::<Vec<_>>().join(" ");
    let note = if m.uncertain {
        " (uncertain: the text has no headings)"
    } else {
        ""
    };
    format!("Main message: “{}”{note}\n", visible(&quote))
}

pub fn count(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

fn duration(secs: u32) -> String {
    match secs {
        0..60 => format!("{secs} s"),
        _ => format!("{} min", secs.div_ceil(60)),
    }
}

fn summary(text: &str, r: &CheckResult) -> String {
    let m = &r.summary;
    let lang = m.lang.as_deref().and_then(|l| Languages::builtin().get(l));
    let length = match lang {
        Some(l) if !l.space_between_sentences => count(text.trim().chars().count(), "character"),
        _ => count(m.words, "word"),
    };
    let mut parts = vec![
        count(r.findings.len(), "finding"),
        count(m.sentences, "sentence"),
        length,
        format!("reads in {}", duration(m.reading_secs)),
        format!("profile {}", r.profile.as_str()),
    ];
    match lang {
        // The grade is a formula for one language.
        Some(l) => parts.push(l.name.to_owned()),
        None => parts.insert(3, format!("grade {}", m.grade.round())),
    }
    if m.off.len() * 2 > Category::ALL.len() {
        // `--only`: the shorter side.
        let only: Vec<_> = Category::ALL
            .iter()
            .filter(|c| !m.off.contains(c))
            .copied()
            .collect();
        parts.push(format!("only: {}", Category::labels(&only)));
    } else if !m.off.is_empty() {
        parts.push(format!("off: {}", Category::labels(&m.off)));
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

/// Says that a block without paragraphs was divided for the check (011 FR-008).
pub fn assumed(paragraphs: &[Paragraph]) -> Option<String> {
    let n = paragraphs.iter().filter(|p| p.assumed).count();
    let real = paragraphs
        .iter()
        .any(|p| !p.assumed && p.kind == ParagraphKind::Paragraph);
    let what = if real {
        "Part of this text"
    } else {
        "This text"
    };
    (n > 0).then(|| {
        format!(
            "{what} has no paragraphs; it was read in {n} assumed ones. The text itself is \
             unchanged."
        )
    })
}

pub fn render(out: &Output, text: &str, r: &CheckResult, paragraphs: &[Paragraph]) -> String {
    let mut s = highlighted(out, text.trim_end(), &r.findings);
    s.push_str("\n\n");
    if r.findings.is_empty() {
        s.push_str("Nothing found.\n\n");
    } else {
        s.push_str(&table(out, &r.findings, paragraphs));
        s.push('\n');
    }
    s.push_str(&out.bold(&summary(text, r)));
    s.push('\n');
    if r.summary.by_category.len() > 1 {
        s.push_str(&out.dim(&per_category(r)));
        s.push('\n');
    }
    if let Some(line) = assumed(paragraphs) {
        s.push_str(&line);
        s.push('\n');
    }
    s
}
