//! Repair of raw text such as OCR output, without a model (specs/011-text-structure FR-009 to
//! FR-014, research R1 to R4). It joins lines and split words, takes out page numbers and
//! lines without words, and moves captions out of sentences. No word is changed. Every step
//! is a [`Change`] that can be refused.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use super::format::{self, Format, Line, Role};
use super::lang::{Function, Language, Languages, Script};
use super::validate;
use crate::{CoreError, Result};

/// A line shorter than this share of the usual width can end a paragraph (R2).
pub const SHORT_LINE: f32 = 0.9;
/// An unfinished line shorter than this share was ended on purpose: a title, an address.
const TITLE_LINE: f32 = 0.55;
/// Longest title in a script without capital letters, in characters.
const TITLE_CHARS: usize = 20;
/// Longest line in capitals that counts as a heading, in characters.
const CAPITALS_CHARS: usize = 80;
/// Characters before and after a line that say how wide the lines are there.
const WIDTH_CHARS: usize = 750;
/// Most lines of one caption.
const CAPTION_LINES: usize = 4;
/// Words with more letters than this are words, not scraps.
const SCRAP_LETTERS: usize = 3;
/// More columns than the other lines have: the first line of a paragraph.
const INDENT: usize = 2;
/// This many spaces inside a line may divide two columns.
const COLUMN_GAP: usize = 3;
/// How far the second column may begin from where it begins in the next line.
const COLUMN_SHIFT: usize = 2;
/// From this share of split words, or of noise, a text looks raw (R4).
const RAW_SHARE: f32 = 0.03;
const RAW_LINES: usize = 8;

/// Whether a dictionary has this word (in lower case).
pub type Known<'a> = &'a dyn Fn(&str) -> bool;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    JoinLines,
    JoinWord,
    /// Two lines joined at a hyphen that belongs to the word.
    KeepHyphen,
    PageNumber,
    Noise,
    MoveCaption,
}

impl ChangeKind {
    pub const ALL: [ChangeKind; 6] = [
        ChangeKind::JoinLines,
        ChangeKind::JoinWord,
        ChangeKind::KeepHyphen,
        ChangeKind::PageNumber,
        ChangeKind::Noise,
        ChangeKind::MoveCaption,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            ChangeKind::JoinLines => "join_lines",
            ChangeKind::JoinWord => "join_word",
            ChangeKind::KeepHyphen => "keep_hyphen",
            ChangeKind::PageNumber => "page_number",
            ChangeKind::Noise => "noise",
            ChangeKind::MoveCaption => "move_caption",
        }
    }
}

/// One step of the repair (data-model §5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    /// `c1`… in text order; the same for the same text.
    pub id: String,
    pub kind: ChangeKind,
    /// False: worth a look.
    pub certain: bool,
    /// The line of the original, from 1.
    pub line: usize,
    /// The words concerned; ` / ` stands for the end of a line.
    pub before: String,
    /// Empty for lines taken out.
    pub after: String,
    pub reason: String,
}

/// Why a line is in doubt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Doubt {
    /// It may be noise.
    Noise,
    /// It may be a line of two columns side by side.
    Columns,
}

impl Doubt {
    pub fn reason(self) -> &'static str {
        match self {
            Doubt::Noise => "The line may be noise. It stays in the text.",
            Doubt::Columns => "These may be two columns side by side. The line stays as it is.",
        }
    }
}

/// A line that could not be judged. It stays in the text as it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoubtfulLine {
    pub line: usize,
    pub text: String,
    pub kind: Doubt,
    pub reason: String,
}

impl DoubtfulLine {
    /// Line `i`, counted from 0.
    fn new(i: usize, text: &str, kind: Doubt) -> Self {
        Self {
            line: i + 1,
            text: text.to_owned(),
            kind,
            reason: kind.reason().to_owned(),
        }
    }
}

/// The repaired text with what was done to it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepairResult {
    pub text: String,
    pub lang: String,
    pub nothing_to_do: bool,
    pub counts: BTreeMap<ChangeKind, usize>,
    pub changes: Vec<Change>,
    pub doubtful_lines: Vec<DoubtfulLine>,
}

// ------------------------------------------------------------------ lines

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Class {
    Blank,
    /// Marks of the format, headings and tables: copied as they are.
    Fixed,
    Text,
    Page,
    Noise,
    /// Text that may be noise.
    Doubt,
    /// Noise in a text that is not raw. It stays on a line of its own.
    Scrap,
}

impl Class {
    fn is_removed(self) -> bool {
        matches!(self, Class::Page | Class::Noise)
    }
}

fn chars(s: &str) -> usize {
    s.chars().count()
}

/// Runs of letters; a hyphen or an apostrophe between letters belongs to the word.
fn words(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = None;
    let mut it = s.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        let next_letter = it.peek().is_some_and(|(_, n)| n.is_alphabetic());
        let inside =
            c.is_alphabetic() || start.is_some() && next_letter && matches!(c, '-' | '\'' | '’');
        match (inside, start) {
            (true, None) => start = Some(i),
            (false, Some(a)) => {
                out.push(&s[a..i]);
                start = None;
            }
            _ => {}
        }
    }
    if let Some(a) = start {
        out.push(&s[a..]);
    }
    out
}

const CLOSING: &[char] = &[
    '"', '\'', '”', '’', '»', '“', '„', '‘', '`', ')', ']', '）', '」', '』', '》', '*', '_',
];
const OPENING: &[char] = &[
    '"', '\'', '“', '„', '«', '‘', '(', '[', '（', '「', '『', '《',
];

fn is_end_mark(c: char, lang: &Language) -> bool {
    lang.end_marks.contains(c) || lang.tight_end_marks.contains(c)
}

/// `s` without closing marks; empty when it ends in a split word and a scrap ("foto-:"),
/// which is the end of nothing.
fn last_mark(s: &str) -> &str {
    let s = s.trim_end_matches(CLOSING);
    let mut end = s.chars().rev().skip(1);
    if end.next() == Some('-') && end.next().is_some_and(char::is_alphabetic) {
        return "";
    }
    s
}

/// Whether the line ends a sentence.
fn finished(s: &str, lang: &Language) -> bool {
    last_mark(s).ends_with(|c| is_end_mark(c, lang))
}

/// The same, or it announces what follows.
fn ends(s: &str, lang: &Language) -> bool {
    finished(s, lang) || last_mark(s).ends_with([':', ';', '：', '；'])
}

/// Whether the line begins in lower case, so that it goes on with something.
fn starts_low(s: &str) -> bool {
    s.trim_start_matches(OPENING)
        .starts_with(char::is_lowercase)
}

/// A letter and a hyphen at the end of the line: the letters before it, and the hyphen.
fn split_word(s: &str) -> Option<(&str, char)> {
    let hyphen = s.chars().next_back()?;
    let rest = &s[..s.len() - hyphen.len_utf8()];
    (matches!(hyphen, '-' | '\u{ad}' | '¬' | '‐') && rest.ends_with(char::is_alphabetic)).then(
        || {
            let a = rest.rfind(|c: char| !c.is_alphabetic()).map_or(0, |i| {
                i + rest[i..].chars().next().map_or(1, char::len_utf8)
            });
            (&rest[a..], hyphen)
        },
    )
}

fn first_letters(s: &str) -> &str {
    let end = s.find(|c: char| !c.is_alphabetic()).unwrap_or(s.len());
    &s[..end]
}

fn is_capitals(s: &str) -> bool {
    let mut letters = s.chars().filter(|c| c.is_alphabetic()).peekable();
    letters.peek().is_some() && letters.all(char::is_uppercase)
}

/// A line in capitals.
fn is_heading(s: &str) -> bool {
    is_capitals(s)
        && words(s).iter().map(|w| chars(w)).sum::<usize>() > SCRAP_LETTERS
        && chars(s) < CAPITALS_CHARS
}

/// `17`, `— 17 —`, `- 17 -`.
fn page_number(s: &str) -> Option<u32> {
    let dash = |c: char| matches!(c, '-' | '–' | '—');
    let inner = s.trim_matches(|c: char| dash(c) || c.is_whitespace());
    // `- 5` is an item of a list.
    let both = s.starts_with(dash) == s.ends_with(dash);
    (both && (1..=4).contains(&inner.len()) && inner.bytes().all(|b| b.is_ascii_digit()))
        .then(|| inner.parse().ok())
        .flatten()
}

/// `---`, `* * *`, `===`: a rule, or the line under a heading.
fn is_rule(s: &str) -> bool {
    let first = s.chars().next().unwrap_or(' ');
    matches!(first, '-' | '*' | '_' | '=')
        && s.matches(first).count() >= 3
        && s.chars().all(|c| c == first || c == ' ')
}

/// A line of a table, and not a scrap that begins with a bar.
fn is_table(s: &str) -> bool {
    s.matches('|').count() >= 2 && (s.contains(char::is_alphanumeric) || s.contains("--"))
}

/// Where text begins again after a wide gap in the line, in characters.
fn gap_ends(s: &str) -> Vec<usize> {
    let mut out = Vec::new();
    let mut gap = 0;
    for (n, c) in s.chars().enumerate() {
        match c {
            '\t' => gap += COLUMN_GAP,
            _ if c.is_whitespace() => gap += 1,
            _ => {
                if gap >= COLUMN_GAP {
                    out.push(n);
                }
                gap = 0;
            }
        }
    }
    out
}

/// The marker of a list item or of direct speech.
fn marker<'a>(text: &'a str, l: &Line) -> Option<&'a str> {
    match &l.role {
        Role::Item { words } => Some(text[l.span.start..words.start].trim_end()),
        _ => None,
    }
}

fn is_dash(marker: &str) -> bool {
    matches!(marker, "—" | "–")
}

/// Columns before the first character.
fn columns(text: &str, l: &Line) -> usize {
    text[l.span.start - l.indent..l.span.start]
        .chars()
        .map(|c| match c {
            '\t' => 4,
            '\u{3000}' => 2,
            _ => 1,
        })
        .sum()
}

/// What a line is, seen after the line of text before it.
fn classify(s: &str, lang: &Language, before: Option<&str>) -> Class {
    let open = before.is_some_and(|b| !ends(b, lang));
    if before.is_some_and(|b| split_word(b).is_some()) && s.starts_with(char::is_alphabetic) {
        return Class::Text;
    }
    // The last piece of a sentence: "ния).", "的。".
    let body = s.trim_end_matches(CLOSING);
    let core = body.trim_end_matches(|c| is_end_mark(c, lang));
    if open && core.len() < body.len() {
        let mut last = core
            .trim_end_matches(CLOSING)
            .chars()
            .rev()
            .take_while(|c| c.is_alphanumeric());
        let need = if lang.space_between_lines { 2 } else { 1 };
        if last.by_ref().take(need).count() == need && (need > 1 || !s.contains(['|', '~', '°'])) {
            return Class::Text;
        }
        // The end mark alone: "。", ").".
        if core.trim_end_matches(CLOSING).is_empty() {
            return Class::Text;
        }
        // "т. д."
        let mut short = s.split_whitespace().map(|w| w.trim_end_matches('.'));
        if s.ends_with('.') && short.all(|w| chars(w) == 1 && starts_low(w)) {
            return Class::Text;
        }
    }
    if page_number(s).is_some() {
        return Class::Page;
    }
    let han = |c: char| Script::of(c.encode_utf8(&mut [0; 4])) == Some(Script::Han);
    let two_han = s
        .chars()
        .zip(s.chars().skip(1))
        .any(|(a, b)| han(a) && han(b));
    if !lang.space_between_lines && two_han {
        return Class::Text;
    }
    let all = words(s);
    let letters: usize = all.iter().map(|w| chars(w)).sum();
    let solid = s.chars().filter(|c| !c.is_whitespace()).count();
    let longest = all.iter().map(|w| chars(w)).max().unwrap_or(0);
    let common = |w: &str| lang.words.common_words.contains(&w.to_lowercase());
    let good: Vec<&str> = all
        .iter()
        .copied()
        .filter(|w| {
            let rest = &w[w.chars().next().map_or(0, char::len_utf8)..];
            let shape = !rest.is_empty() && rest.chars().all(|c| !c.is_uppercase())
                || is_capitals(w)
                || w.contains('-');
            shape && (chars(w) > SCRAP_LETTERS || common(w))
        })
        .collect();
    let digits = s.chars().filter(|c| c.is_numeric()).count();
    match good.as_slice() {
        // A date, a price, a part of a list of sources.
        [] if digits > 0 && all.is_empty() && solid > SCRAP_LETTERS
            || digits > 1 && (letters + digits) * 2 >= solid =>
        {
            Class::Doubt
        }
        // A name or an answer alone on its line: "Tom", "Yes!"
        [] if all.len() == 1
            && letters >= SCRAP_LETTERS
            && solid - letters <= 1
            && all[0].starts_with(char::is_uppercase) =>
        {
            Class::Doubt
        }
        [] if letters <= SCRAP_LETTERS || letters * 2 < solid || all.len() >= 2 && longest <= 2 => {
            Class::Noise
        }
        [] => Class::Doubt,
        [one] if chars(one) == 1 && letters <= 2 && !one.contains(han) => Class::Noise,
        [one] if chars(one) <= SCRAP_LETTERS && solid <= 6 && !(open && ends(s, lang)) => {
            Class::Doubt
        }
        _ if good.iter().map(|w| chars(w)).sum::<usize>() * 5 < solid * 2 => Class::Doubt,
        _ => Class::Text,
    }
}

// ------------------------------------------------------------------ what belongs together

/// How a line stands to the line of text before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Relation {
    /// Goes on with it, without doubt or not.
    Joined { certain: bool },
    /// Begins a new paragraph.
    New,
    /// A line of its own in the same list or verse: no blank line comes between them.
    Same,
}

/// The lines of a text with their classes.
struct Lines<'a> {
    text: &'a str,
    lines: Vec<Line>,
    class: Vec<Class>,
    lang: Vec<&'a Language>,
}

impl<'a> Lines<'a> {
    /// The lines for a repair. Only in raw text a short piece with letters or figures is
    /// noise; elsewhere it can be the end of a sentence: "(< 15 s)."
    fn of(text: &'a str, format: Format, languages: &'a Languages, whole: &'a Language) -> Self {
        let mut out = Self::classified(text, format, languages, whole);
        let only_noise = out
            .class
            .iter()
            .all(|c| *c == Class::Blank || c.is_removed());
        if !only_noise && out.look_raw() != Some(true) {
            for i in 0..out.lines.len() {
                if out.class[i] == Class::Noise && out.s(i).contains(char::is_alphanumeric) {
                    out.class[i] = Class::Scrap;
                }
            }
        }
        out
    }

    /// Whether the text is raw output (R4); `None` when it is too short to tell.
    fn look_raw(&self) -> Option<bool> {
        let lines: Vec<usize> = (0..self.lines.len())
            .filter(|&i| !matches!(self.class[i], Class::Blank | Class::Fixed))
            .collect();
        if lines.len() < RAW_LINES {
            return None;
        }
        let split = lines
            .windows(2)
            .filter(|p| split_word(self.s(p[0])).is_some() && starts_low(self.s(p[1])))
            .count();
        // A scrap with letters can also be a short piece of a good text, and is no sign.
        let scrap = |i: usize| {
            self.class[i] == Class::Page
                || self.class[i] == Class::Noise && !self.s(i).contains(char::is_alphanumeric)
        };
        let noise = lines.iter().filter(|&&i| scrap(i)).count();
        let pages: Vec<u32> = lines
            .iter()
            .filter(|&&i| self.class[i] == Class::Page)
            .filter_map(|&i| page_number(self.s(i)))
            .collect();
        // One such line can be in every text.
        let many = |n: usize| n > 1 && n as f32 >= lines.len() as f32 * RAW_SHARE;
        let follow = |p: &[u32]| p[0] < p[1] && p[1] - p[0] <= 3;
        Some(many(split) || many(noise) || pages.windows(2).any(follow))
    }

    fn classified(
        text: &'a str,
        format: Format,
        languages: &'a Languages,
        whole: &'a Language,
    ) -> Self {
        let lines = format::lines(text, format);
        let mut out = Self {
            text,
            class: Vec::with_capacity(lines.len()),
            lang: lines
                .iter()
                .map(|l| {
                    let s = l.text(text);
                    let found = languages.of_paragraph(s, Some(whole));
                    // A scrap says nothing about its language.
                    found
                        .filter(|_| words(s).len() > SCRAP_LETTERS)
                        .unwrap_or(whole)
                })
                .collect(),
            lines,
        };
        out.classify(format);
        out
    }

    fn s(&self, i: usize) -> &'a str {
        self.lines[i].text(self.text)
    }

    fn classify(&mut self, format: Format) {
        // Lines between `---` at the top of a Markdown file.
        let front = (format == Format::Markdown
            && self.lines.first().is_some_and(|_| self.s(0) == "---"))
        .then(|| (1..self.lines.len()).find(|i| self.s(*i) == "---"))
        .flatten()
        .unwrap_or(0);
        let mut before: Option<usize> = None;
        for i in 0..self.lines.len() {
            let s = self.s(i);
            // `<br>`, `[1]: https://…`
            let markup = format != Format::Org
                && (s.starts_with('<') && s.ends_with('>') && s.len() > 2
                    || s.starts_with('[') && s.contains("]: "));
            // In Markdown one bar makes a table; in raw text it is mostly a scrap.
            let bar = s.starts_with('|') && !is_table(s);
            let class = match &self.lines[i].role {
                Role::Blank => Class::Blank,
                _ if i <= front && front > 0 => Class::Fixed,
                Role::Fixed if format == Format::Org || !bar || self.fenced(i) => Class::Fixed,
                Role::Heading { .. } | Role::Quote => Class::Fixed,
                _ if is_rule(s) || markup => Class::Fixed,
                _ => classify(s, self.lang[i], before.map(|b| self.s(b))),
            };
            match class {
                Class::Text | Class::Doubt => before = Some(i),
                Class::Fixed => before = None,
                _ => {}
            }
            self.class.push(class);
        }
        // Numbers right under each other are a column of a table.
        let numbers: Vec<usize> = (0..self.lines.len())
            .filter(|&i| {
                let page =
                    |j: Option<usize>| j.and_then(|j| self.class.get(j)) == Some(&Class::Page);
                page(Some(i)) && (page(i.checked_sub(1)) || page(Some(i + 1)))
            })
            .collect();
        for i in numbers {
            self.class[i] = Class::Doubt;
        }
    }

    /// Whether a fixed line is inside a fence and not in a table.
    fn fenced(&self, i: usize) -> bool {
        let fence =
            |j: &usize| self.lines[*j].role == Role::Fixed && self.s(*j).starts_with(['`', '~']);
        (0..i).filter(fence).count() % 2 == 1
    }

    /// Lines that stay where they are, or are joined.
    fn kept(&self) -> Vec<usize> {
        (0..self.lines.len())
            .filter(|&i| self.class[i] != Class::Blank && !self.class[i].is_removed())
            .collect()
    }

    /// The usual width of the lines near each kept line. Long lines weigh more, so that a
    /// joined paragraph counts like the lines it was made of.
    fn widths(&self, kept: &[usize]) -> HashMap<usize, usize> {
        let size: Vec<usize> = kept.iter().map(|&i| chars(self.s(i))).collect();
        let mut out = HashMap::new();
        for n in 0..kept.len() {
            let (mut a, mut left) = (n, 0);
            while a > 0 && left < WIDTH_CHARS {
                a -= 1;
                left += size[a];
            }
            let (mut b, mut right) = (n + 1, 0);
            while b < kept.len() && right < WIDTH_CHARS {
                right += size[b];
                b += 1;
            }
            let mut near = size[a..b].to_vec();
            near.sort_unstable();
            let all: usize = near.iter().sum();
            let mut sum = 0;
            let usual = near.iter().find(|w| {
                sum += **w;
                sum * 10 >= all * 6
            });
            out.insert(kept[n], usual.copied().unwrap_or(0));
        }
        out
    }
}

/// Looks at pairs of lines that follow each other.
struct Pairs<'a, 'l> {
    l: &'l Lines<'a>,
    widths: HashMap<usize, usize>,
    /// Blank lines stand after nearly every line and mean nothing.
    airy: bool,
    /// The smallest usual indent.
    margin: usize,
    /// Lines of verses.
    verse: HashSet<usize>,
    /// Lines that may stand in two columns.
    side_by_side: HashSet<usize>,
}

impl<'a, 'l> Pairs<'a, 'l> {
    fn new(l: &'l Lines<'a>, kept: &[usize]) -> Self {
        let mut columns: Vec<usize> = kept.iter().map(|&i| columns(l.text, &l.lines[i])).collect();
        columns.sort_unstable();
        let mut out = Self {
            widths: l.widths(kept),
            airy: false,
            margin: columns.get(columns.len() / 10).copied().unwrap_or(0),
            verse: HashSet::new(),
            side_by_side: HashSet::new(),
            l,
        };
        let (mut gaps, mut open) = (0, 0);
        for p in kept.windows(2) {
            if out.blank(p[0], p[1]) {
                gaps += 1;
                let (a, b) = (l.s(p[0]), l.s(p[1]));
                let caseless = !l.lang[p[0]].space_between_lines;
                open += usize::from(!ends(a, l.lang[p[0]]) && (caseless || starts_low(b)));
            }
        }
        out.airy = kept.len() > 5 && gaps * 10 > kept.len() * 7 && open * 4 > gaps;
        out.find_verses(kept);
        out.find_columns(kept);
        out
    }

    /// Whether a blank line is between two lines.
    fn blank(&self, a: usize, b: usize) -> bool {
        !self.airy && self.l.class[a + 1..b].contains(&Class::Blank)
    }

    fn removed(&self, a: usize, b: usize) -> bool {
        self.l.class[a + 1..b].iter().any(|c| c.is_removed())
    }

    /// Whether line `i` is shorter than `share` of the width near it.
    fn shorter(&self, i: usize, share: f32) -> bool {
        (chars(self.l.s(i)) as f32) < self.widths.get(&i).copied().unwrap_or(0) as f32 * share
    }

    /// Three or more lines between blank ones that all begin like a sentence without all
    /// ending like one. In a script without capitals every line ends with a mark.
    fn find_verses(&mut self, kept: &[usize]) {
        let mut start = 0;
        for n in 1..=kept.len() {
            if n < kept.len() && kept[n] == kept[n - 1] + 1 {
                continue;
            }
            let run = &kept[start..n];
            start = n;
            let caseless = |i: usize| !self.l.lang[i].space_between_lines;
            let begins = run.iter().all(|&i| {
                let s = self.l.s(i);
                let marked = s.ends_with(['，', '。', '！', '？', '；']);
                self.l.lines[i].role == Role::Text
                    && if caseless(i) {
                        marked
                    } else {
                        s.trim_start_matches(OPENING)
                            .starts_with(char::is_uppercase)
                    }
            });
            let some_open = run.iter().any(|&i| !finished(self.l.s(i), self.l.lang[i]));
            if run.len() > 2 && begins && some_open {
                self.verse.extend(run);
            }
        }
    }

    /// Neighbouring lines whose text goes on after a wide gap at the same place.
    fn find_columns(&mut self, kept: &[usize]) {
        let l = self.l;
        let ends = |i: usize| -> Vec<usize> {
            let indent = columns(l.text, &l.lines[i]);
            gap_ends(l.s(i)).iter().map(|n| n + indent).collect()
        };
        let mut before: Option<(usize, Vec<usize>)> = None;
        for &i in kept {
            let here = if l.class[i] == Class::Fixed {
                Vec::new()
            } else {
                ends(i)
            };
            if let Some((p, there)) = &before
                && there
                    .iter()
                    .any(|a| here.iter().any(|b| a.abs_diff(*b) <= COLUMN_SHIFT))
            {
                self.side_by_side.extend([*p, i]);
            }
            before = Some((i, here));
        }
    }

    fn is_caption(&self, i: usize) -> bool {
        let s = self.l.s(i);
        self.l.lang[i].words.caption_words.iter().any(|w| {
            s.strip_prefix(w.trim_end_matches('.')).is_some_and(|r| {
                r.trim_start_matches('.')
                    .trim_start()
                    .starts_with(char::is_numeric)
            })
        })
    }

    /// A short line of its own in a script without capital letters. `before` is the line of
    /// text before it.
    fn is_title(&self, i: usize, before: Option<usize>, after: Option<usize>) -> bool {
        let s = self.l.s(i);
        let alone = before
            .is_none_or(|b| self.l.class[b] == Class::Fixed || ends(self.l.s(b), self.l.lang[b]));
        !self.l.lang[i].space_between_lines
            && alone
            && !s.ends_with(['，', '、', '：', '；', ','])
            && !ends(s, self.l.lang[i])
            && chars(s) <= TITLE_CHARS
            && (after.is_none_or(|a| self.blank(i, a)) && self.shorter(i, 0.8)
                || self.shorter(i, TITLE_LINE))
    }

    /// Captions that cut a sentence: positions in `kept` of their lines (R4).
    fn captions(&self, kept: &[usize]) -> Vec<std::ops::Range<usize>> {
        let l = self.l;
        let apart = |a: usize, b: usize| self.blank(a, b) || self.removed(a, b);
        let doubt = |n: usize| matches!(l.class[kept[n]], Class::Doubt | Class::Scrap);
        let mut out: Vec<std::ops::Range<usize>> = Vec::new();
        let mut n = 1;
        while n + 1 < kept.len() {
            let mut start = n;
            n += 1;
            if !self.is_caption(kept[start]) {
                continue;
            }
            // Scraps beside a caption are from the same picture.
            let least = out.last().map_or(1, |r| r.end + 1);
            while start > least && doubt(start - 1) {
                start -= 1;
            }
            let mut end = n;
            loop {
                end = self.caption_end(kept, end - 1);
                end = (end..kept.len()).find(|&n| !doubt(n)).unwrap_or(end);
                // The caption of the next picture.
                if kept.get(end).is_none_or(|&i| !self.is_caption(i)) {
                    break;
                }
                end += 1;
            }
            let Some(&next) = kept.get(end) else { break };
            let (a, last) = (kept[start - 1], kept[end - 1]);
            let text = |i: usize| l.class[i] != Class::Fixed;
            let caseless = !l.lang[next].space_between_lines;
            // "as shown in / Fig. 3 of this book, the lens / is": a line of the sentence.
            let of_its_own =
                apart(a, kept[start]) || apart(last, next) || self.shorter(last, SHORT_LINE);
            if text(a)
                && text(next)
                && !ends(l.s(a), l.lang[a])
                && of_its_own
                && (starts_low(l.s(next)) || caseless && !self.is_title(next, Some(last), None))
            {
                out.push(start..end);
                n = end + 1;
            }
        }
        out
    }

    /// Where the lines of the caption at `start` end: a full line without an end mark goes on
    /// in the next one, and short lines belong to it until one ends a sentence.
    fn caption_end(&self, kept: &[usize], start: usize) -> usize {
        let l = self.l;
        let mut end = start + 1;
        while end < kept.len() && end - start < CAPTION_LINES {
            let (last, next) = (kept[end - 1], kept[end]);
            let apart = self.blank(last, next) || self.removed(last, next);
            let goes_on = split_word(l.s(last)).is_some()
                || !ends(l.s(last), l.lang[last]) && !self.shorter(last, SHORT_LINE);
            let more = goes_on
                || self.shorter(next, 0.8)
                    && (!starts_low(l.s(next)) || !ends(l.s(last), l.lang[last]));
            if !self.is_caption(next) && (apart || !more) {
                break;
            }
            end += 1;
        }
        end
    }

    /// How line `c` stands to line `p`; `first` is the first line of the paragraph `p` is in,
    /// `before` the line before `p`, and `cut` tells that something between them goes away.
    fn relation(
        &self,
        p: usize,
        c: usize,
        first: usize,
        before: Option<usize>,
        cut: bool,
    ) -> Relation {
        let l = self.l;
        let (a, b) = (l.s(p), l.s(c));
        let lang = l.lang[p];
        if [p, c]
            .iter()
            .any(|&i| matches!(l.class[i], Class::Fixed | Class::Scrap))
        {
            return Relation::Same;
        }
        let list = marker(l.text, &l.lines[first]);
        let blank = self.blank(p, c);
        let item = marker(l.text, &l.lines[c]);
        // Lines under an item that are indented belong to the list and stay as they are.
        if list.is_some_and(|m| !is_dash(m)) && item.is_none() && l.lines[c].indent > 0 {
            return Relation::Same;
        }
        let split = split_word(a).is_some() && b.starts_with(char::is_alphabetic);
        match (is_heading(a) && !split, is_heading(b) && !split) {
            (true, true) => return Relation::Same,
            (false, false) => {}
            _ => return Relation::New,
        }
        let low = starts_low(b);
        if split {
            let name = b.starts_with(char::is_uppercase) && !is_capitals(first_letters(b));
            if name && (blank || cut || self.is_caption(c)) {
                return Relation::New;
            }
            return Relation::Joined { certain: true };
        }
        let finished = finished(a, lang);
        let ends = ends(a, lang);
        let short = self.shorter(p, SHORT_LINE);
        if let Some(m) = item {
            let same = list.is_some_and(|f| f == m || !is_dash(f) && !is_dash(m));
            // "— Yes, — they said, / — and left."
            let speech = is_dash(m) && !ends && starts_low(b[m.len()..].trim_start());
            if !speech && (same || ends || short || blank) {
                return if same { Relation::Same } else { Relation::New };
            }
        }
        if self.verse.contains(&p) && self.verse.contains(&c) && !blank && !cut {
            return Relation::Same;
        }
        if (blank || cut) && self.is_caption(first) && p < first + CAPTION_LINES {
            return Relation::New;
        }
        if self.is_caption(c) && (ends || blank || cut || short) {
            return Relation::New;
        }
        let new = |yes: bool, certain: bool| {
            if yes {
                Relation::New
            } else {
                Relation::Joined { certain }
            }
        };
        let indented = columns(l.text, &l.lines[c]) >= self.margin + INDENT;
        if !lang.space_between_lines {
            let title =
                self.is_title(p, before, Some(c)) || (blank || cut) && self.is_title(c, None, None);
            return if blank || cut {
                new(finished || title, true)
            } else {
                new(finished && (short || indented) || title, true)
            };
        }
        if blank || cut {
            return if low {
                new(finished && blank, true)
            } else {
                // An unfinished line before a page number, and a name after it.
                new(ends || short || !cut, false)
            };
        }
        new(
            finished && short || ends && indented || !ends && !low && self.shorter(p, TITLE_LINE),
            true,
        )
    }
}

// ------------------------------------------------------------------ hyphens

struct Hyphens<'k> {
    /// How often a word is in the text, in lower case and without the split ones.
    seen: HashMap<String, usize>,
    known: Option<Known<'k>>,
}

/// Whether the hyphen goes, whether that is certain, and why.
struct Decision {
    join: bool,
    certain: bool,
    reason: &'static str,
}

const SPLIT: &str = "The word was split at the end of a line.";

impl<'k> Hyphens<'k> {
    fn new(l: &Lines<'_>, known: Option<Known<'k>>) -> Self {
        let mut seen = HashMap::new();
        let mut after_split = false;
        for (i, class) in l.class.iter().enumerate() {
            if *class != Class::Text {
                continue;
            }
            let s = l.s(i);
            let split = split_word(s).is_some();
            let all = words(s);
            let end = all.len() - usize::from(split && !all.is_empty());
            for w in all[..end].iter().skip(usize::from(after_split)) {
                *seen.entry(w.to_lowercase()).or_default() += 1;
            }
            after_split = split;
        }
        Self { seen, known }
    }

    /// The order of R3: the spelling elsewhere in the text, a dictionary, the rules of the
    /// language; else the word was split.
    /// `middle`: a hyphen stands before `a` too, as in "minute-by-minute".
    fn decide(&self, a: &str, b: &str, hyphen: char, middle: bool, lang: &Language) -> Decision {
        let make = |join, certain, reason| Decision {
            join,
            certain,
            reason,
        };
        if hyphen != '-' && hyphen != '‐' {
            return make(true, true, SPLIT);
        }
        let capitals = is_capitals(a) && is_capitals(b) && chars(a) > 1;
        if b.starts_with(char::is_uppercase) && !capitals {
            return make(
                false,
                true,
                "A capital letter follows the hyphen, as in a double name.",
            );
        }
        if is_capitals(a) && !capitals {
            return make(
                false,
                true,
                "Capital letters before a hyphen, as in “X-ray”.",
            );
        }
        let (a, b) = (a.to_lowercase(), b.to_lowercase());
        let (joined, hyphened) = (format!("{a}{b}"), format!("{a}-{b}"));
        let w = &lang.words;
        let common = |x: &str| w.common_words.contains(x);
        let count = |x: &str| self.seen.get(x).copied().unwrap_or(0) + usize::from(common(x));
        match count(&joined).cmp(&count(&hyphened)) {
            std::cmp::Ordering::Greater => return make(true, true, SPLIT),
            std::cmp::Ordering::Less => {
                return make(
                    false,
                    true,
                    "The word is written with a hyphen elsewhere in the text.",
                );
            }
            std::cmp::Ordering::Equal => {}
        }
        let known = |x: &str| self.known.is_some_and(|k| k(x));
        match (known(&joined), known(&hyphened)) {
            (true, true) => {
                return make(
                    true,
                    false,
                    "A dictionary has the word with and without a hyphen.",
                );
            }
            (true, false) => return make(true, true, SPLIT),
            (false, true) => {
                return make(false, true, "A dictionary has the word with this hyphen.");
            }
            (false, false) => {}
        }
        let word = |x: &str| common(x) || self.seen.contains_key(x) || known(x);
        let long = |x: &str, n: usize| chars(x) >= n;
        let rule = middle && common(&a) && word(&b)
            || w.hyphen_starts.contains(&a) && word(&b) && long(&b, 3)
            || w.hyphen_ends.contains(&b) && word(&a)
            || w.hyphen_pairs
                .iter()
                .any(|(start, end)| a == *start && b.ends_with(end.as_str()) && long(&b, 5));
        if rule {
            return make(
                false,
                false,
                "Words of this kind are written with a hyphen.",
            );
        }
        let min = if self.known.is_some() { 3 } else { 4 };
        if word(&a) && word(&b) && long(&a, min) && long(&b, min) {
            return make(false, false, "Both halves are words of their own.");
        }
        make(true, true, SPLIT)
    }
}

// ------------------------------------------------------------------ the repair

/// Two lines that become one.
#[derive(Debug, Clone, Copy)]
struct Join {
    change: usize,
    /// Bytes to take from the end of the first line: the hyphen.
    cut: usize,
    space: bool,
}

/// All changes that a text needs. [`Repair::result`] applies them.
pub struct Repair<'a> {
    text: &'a str,
    lang: &'static str,
    lines: Vec<Line>,
    /// The change that takes out a line.
    removed: HashMap<usize, usize>,
    /// By the second line, with the first one.
    joins: HashMap<usize, (usize, Join)>,
    /// Lines that begin a paragraph.
    starts: HashSet<usize>,
    /// Lines of a caption, the change that moves them, and the line they stand behind.
    captions: Vec<(Vec<usize>, usize, usize)>,
    changes: Vec<Change>,
    doubtful: Vec<DoubtfulLine>,
    /// Lines left alone because they may stand in two columns.
    columns: BTreeSet<usize>,
}

fn only_noise() -> CoreError {
    CoreError::InvalidInput("there are no words in this text, only noise".into())
}

/// The last word of `a` and the first one of `b`.
fn around(a: &str, b: &str, lang: &Language) -> (String, String) {
    if !lang.space_between_lines {
        let n = chars(a);
        return (
            a.chars().skip(n.saturating_sub(4)).collect(),
            b.chars().take(4).collect(),
        );
    }
    (
        a.split_whitespace().next_back().unwrap_or("").to_owned(),
        b.split_whitespace().next().unwrap_or("").to_owned(),
    )
}

impl<'a> Repair<'a> {
    /// Finds what to repair in `text`. `known` asks the installed dictionaries, if any.
    pub fn of(
        text: &'a str,
        format: Format,
        languages: &Languages,
        known: Option<Known<'_>>,
    ) -> Result<Self> {
        validate(text)?;
        if Script::of(text).is_none() {
            return Err(only_noise());
        }
        let whole = languages
            .recognise_file(text, format)
            .ok_or_else(|| languages.not_supported())?;
        whole.require(Function::Repair)?;
        let l = Lines::of(text, format, languages, whole);
        let kept = l.kept();
        if kept.is_empty() {
            return Err(only_noise());
        }
        let pairs = Pairs::new(&l, &kept);
        let hyphens = Hyphens::new(&l, known);
        let mut out = Self {
            text,
            lang: whole.code,
            removed: HashMap::new(),
            joins: HashMap::new(),
            starts: HashSet::new(),
            captions: Vec::new(),
            changes: Vec::new(),
            doubtful: Vec::new(),
            columns: BTreeSet::new(),
            lines: Vec::new(),
        };
        out.find_lines(&l);

        let captions = pairs.captions(&kept);
        let in_caption: HashSet<usize> = captions
            .iter()
            .flat_map(|r| kept[r.clone()].iter().copied())
            .collect();
        for r in &captions {
            let lines = kept[r.clone()].to_vec();
            out.join_all(&pairs, &hyphens, &lines, &in_caption);
        }
        let main: Vec<usize> = kept
            .iter()
            .copied()
            .filter(|i| !in_caption.contains(i))
            .collect();
        out.join_all(&pairs, &hyphens, &main, &in_caption);
        for r in &captions {
            out.move_caption(&l, &main, &kept[r.clone()]);
        }
        drop(pairs);
        out.list_columns(&l);
        out.lines = l.lines;
        out.number();
        Ok(out)
    }

    fn change(
        &mut self,
        kind: ChangeKind,
        certain: bool,
        line: usize,
        words: (String, String),
        reason: &str,
    ) -> usize {
        self.changes.push(Change {
            id: String::new(),
            kind,
            certain,
            line: line + 1,
            before: words.0,
            after: words.1,
            reason: reason.to_owned(),
        });
        self.changes.len() - 1
    }

    fn find_lines(&mut self, l: &Lines<'_>) {
        for (i, class) in l.class.iter().enumerate() {
            let s = l.s(i).to_owned();
            let (kind, reason) = match class {
                Class::Page => (ChangeKind::PageNumber, "A number alone on its line."),
                Class::Noise => (ChangeKind::Noise, "The line has no words."),
                Class::Doubt | Class::Scrap => {
                    self.doubtful.push(DoubtfulLine::new(i, &s, Doubt::Noise));
                    continue;
                }
                _ => continue,
            };
            let c = self.change(kind, true, i, (s, String::new()), reason);
            self.removed.insert(i, c);
        }
    }

    fn list_columns(&mut self, l: &Lines<'_>) {
        for i in std::mem::take(&mut self.columns) {
            if !self.doubtful.iter().any(|d| d.line == i + 1) {
                let line = DoubtfulLine::new(i, l.s(i), Doubt::Columns);
                self.doubtful.push(line);
            }
        }
        self.doubtful.sort_by_key(|d| d.line);
    }

    /// Joins the lines of `flow`, which are read one after another.
    fn join_all(
        &mut self,
        pairs: &Pairs<'_, '_>,
        hyphens: &Hyphens<'_>,
        flow: &[usize],
        captions: &HashSet<usize>,
    ) {
        let l = pairs.l;
        let mut first = flow[0];
        self.starts.insert(first);
        for n in 1..flow.len() {
            let (p, c) = (flow[n - 1], flow[n]);
            let before = n.checked_sub(2).map(|m| flow[m]);
            let cut = pairs.removed(p, c) || (p + 1..c).any(|i| captions.contains(&i));
            let mut relation = pairs.relation(p, c, first, before, cut);
            // Reading on from line to line would mix the columns.
            let side = [p, c].map(|i| pairs.side_by_side.contains(&i));
            let together = side == [true; 2] && !cut && !pairs.blank(p, c);
            if side != [false; 2]
                && (matches!(relation, Relation::Joined { .. })
                    || relation == Relation::New && together)
            {
                relation = Relation::Same;
                self.columns
                    .extend([p, c].iter().zip(side).filter(|x| x.1).map(|x| *x.0));
            }
            let certain = match relation {
                Relation::Joined { certain } => certain,
                relation => {
                    // The lines under an item belong to it.
                    let under = relation == Relation::Same
                        && marker(l.text, &l.lines[c]).is_none()
                        && l.lines[c].indent > 0
                        && marker(l.text, &l.lines[first]).is_some();
                    if !under {
                        first = c;
                    }
                    if relation == Relation::New {
                        self.starts.insert(c);
                    }
                    continue;
                }
            };
            let join = self.join(l, hyphens, p, c, certain);
            self.joins.insert(c, (p, join));
        }
    }

    fn join(
        &mut self,
        l: &Lines<'_>,
        hyphens: &Hyphens<'_>,
        p: usize,
        c: usize,
        certain: bool,
    ) -> Join {
        let (a, b) = (l.s(p), l.s(c));
        if let Some((start, hyphen)) = split_word(a).filter(|_| b.starts_with(char::is_alphabetic))
        {
            let end = first_letters(b);
            let middle = a[..a.len() - hyphen.len_utf8() - start.len()].ends_with('-');
            let d = hyphens.decide(start, end, hyphen, middle, l.lang[p]);
            let (kind, after) = if d.join {
                (ChangeKind::JoinWord, format!("{start}{end}"))
            } else {
                (ChangeKind::KeepHyphen, format!("{start}{hyphen}{end}"))
            };
            let before = format!("{start}{hyphen} / {end}");
            return Join {
                change: self.change(kind, certain && d.certain, p, (before, after), d.reason),
                cut: if d.join { hyphen.len_utf8() } else { 0 },
                space: false,
            };
        }
        let (x, y) = around(a, b, l.lang[p]);
        let alnum = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
        // "1990- / 1995" is one word.
        let mut last = a.chars().rev();
        let tied = last.next() == Some('-') && alnum(last.next()) && alnum(b.chars().next());
        let ascii = a.ends_with(|c: char| c.is_ascii_alphanumeric())
            && b.starts_with(|c: char| c.is_ascii_alphanumeric());
        let spaced = l.lang[p].space_between_lines && l.lang[c].space_between_lines;
        let space = !tied && (spaced || ascii);
        let kind = if tied {
            ChangeKind::KeepHyphen
        } else {
            ChangeKind::JoinLines
        };
        let reason = if ends(a, l.lang[p]) {
            "The line before is full, so the paragraph goes on."
        } else {
            "The sentence goes on in the next line."
        };
        let after = format!("{x}{}{y}", if space { " " } else { "" });
        Join {
            change: self.change(kind, certain, p, (format!("{x} / {y}"), after), reason),
            cut: 0,
            space,
        }
    }

    /// Puts a caption behind the paragraph it interrupts.
    fn move_caption(&mut self, l: &Lines<'_>, main: &[usize], lines: &[usize]) {
        let after = main.partition_point(|i| *i < lines[0]);
        // Only when the two halves become one sentence.
        if main.get(after).is_none_or(|i| !self.joins.contains_key(i)) {
            return;
        }
        let mut end = after;
        while end + 1 < main.len() && self.joins.contains_key(&main[end + 1]) {
            end += 1;
        }
        let words: Vec<&str> = lines.iter().map(|&i| l.s(i)).collect();
        let words = words.join(" / ");
        let c = self.change(
            ChangeKind::MoveCaption,
            false,
            lines[0],
            (words.clone(), words),
            "The caption cuts a sentence in two; it now stands behind the paragraph.",
        );
        self.captions.push((lines.to_vec(), c, main[end]));
    }

    /// Orders the changes by their lines and gives them their ids.
    fn number(&mut self) {
        let mut order: Vec<usize> = (0..self.changes.len()).collect();
        order.sort_by_key(|&i| (self.changes[i].line, self.changes[i].kind));
        let mut new = vec![0; order.len()];
        for (n, &old) in order.iter().enumerate() {
            new[old] = n;
        }
        let mut sorted: Vec<Change> = order.iter().map(|&i| self.changes[i].clone()).collect();
        for (n, c) in sorted.iter_mut().enumerate() {
            c.id = format!("c{}", n + 1);
        }
        self.changes = sorted;
        self.removed.values_mut().for_each(|c| *c = new[*c]);
        self.joins
            .values_mut()
            .for_each(|(_, j)| j.change = new[j.change]);
        self.captions.iter_mut().for_each(|(_, c, _)| *c = new[*c]);
    }

    /// All changes, also those a caller may refuse.
    pub fn changes(&self) -> &[Change] {
        &self.changes
    }

    /// The text without the changes named in `refuse`, by id or by kind. It is the same as if
    /// they had never been proposed.
    pub fn result(&self, refuse: &[String]) -> Result<RepairResult> {
        let mut applied = vec![true; self.changes.len()];
        for r in refuse {
            let r = r.trim();
            let mut found = false;
            if let Some(kind) = ChangeKind::ALL.into_iter().find(|k| k.as_str() == r) {
                found = true;
                for (c, a) in self.changes.iter().zip(&mut applied) {
                    *a &= c.kind != kind;
                }
            }
            if let Some(i) = self.changes.iter().position(|c| c.id == r) {
                found = true;
                applied[i] = false;
            }
            if !found {
                let kinds: Vec<_> = ChangeKind::ALL.iter().map(|k| k.as_str()).collect();
                return Err(CoreError::InvalidInput(format!(
                    "there is no change '{r}'; use an id such as c1, up to c{}, or a kind: {}",
                    self.changes.len(),
                    kinds.join(", ")
                )));
            }
        }
        let text = self.build(&mut applied);
        let changes: Vec<Change> = self
            .changes
            .iter()
            .zip(&applied)
            .filter(|(_, a)| **a)
            .map(|(c, _)| c.clone())
            .collect();
        let mut counts = BTreeMap::new();
        for c in &changes {
            *counts.entry(c.kind).or_default() += 1;
        }
        Ok(RepairResult {
            text,
            lang: self.lang.to_owned(),
            nothing_to_do: self.changes.is_empty(),
            counts,
            changes,
            doubtful_lines: self.doubtful.clone(),
        })
    }

    /// The text from the changes that are `applied`. A join over a line that stays where it is
    /// cannot be done, and is taken back.
    fn build(&self, applied: &mut [bool]) -> String {
        let mut order: Vec<usize> = Vec::new();
        let mut moved: HashMap<usize, Vec<usize>> = HashMap::new();
        let mut in_caption: HashSet<usize> = HashSet::new();
        for (lines, c, behind) in &self.captions {
            if applied[*c] {
                moved.entry(*behind).or_default().extend(lines);
                in_caption.extend(lines);
            }
        }
        for i in 0..self.lines.len() {
            let gone = self.removed.get(&i).is_some_and(|c| applied[*c]);
            if self.lines[i].is_blank() || gone || in_caption.contains(&i) {
                continue;
            }
            order.push(i);
            if let Some(lines) = moved.get(&i) {
                order.extend(lines);
            }
        }
        // A caption goes behind the paragraph even when a join in it was refused.
        let joined = |k: usize| -> Option<Join> {
            let (p, j) = self.joins.get(&order[k])?;
            (k > 0 && *p == order[k - 1]).then_some(*j)
        };
        let mut done: HashSet<usize> = HashSet::new();
        let mut joins: Vec<Option<Join>> = Vec::with_capacity(order.len());
        for k in 0..order.len() {
            let j = joined(k).filter(|j| applied[j.change]);
            done.extend(j.map(|j| j.change));
            joins.push(j);
        }
        for (_, j) in self.joins.values() {
            applied[j.change] &= done.contains(&j.change);
        }

        let Some((&first, &last)) = order.first().zip(order.last()) else {
            return String::new();
        };
        // Whether the paragraph at `k` was made of several lines.
        let mut long = vec![false; order.len()];
        let mut start = 0;
        for k in 1..=order.len() {
            if k == order.len() || joins[k].is_none() {
                long[start..k].fill(k - start > 1);
                start = k;
            }
        }
        let break_ = if self.text.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        let span = |i: usize| self.lines[i].span.clone();
        let filled: Vec<usize> = (0..self.lines.len())
            .filter(|&i| !self.lines[i].is_blank())
            .collect();
        let at = |i: usize| filled.partition_point(|x| *x < i);
        let mut out = String::with_capacity(self.text.len());
        if first == filled[0] {
            out.push_str(&self.text[..span(first).start]);
        }
        for (k, &i) in order.iter().enumerate() {
            let cut = joins.get(k + 1).copied().flatten().map_or(0, |j| j.cut);
            if k > 0 && joins[k].is_none() {
                let p = order[k - 1];
                let new = self.starts.contains(&i);
                let between = || &self.text[span(p).end..span(i).start];
                if at(i) == at(p) + 1 {
                    let blank = i > p + 1;
                    if blank || !(new && (long[k - 1] || long[k])) {
                        out.push_str(between());
                    } else {
                        out.push_str(break_);
                        out.push_str(break_);
                    }
                } else {
                    // Something between them was taken out or moved.
                    let blank = i < p || (p..i).any(|x| self.lines[x].is_blank());
                    out.push_str(break_);
                    if new || blank {
                        out.push_str(break_);
                    } else {
                        let start = span(i).start;
                        out.push_str(&self.text[start - self.lines[i].indent..start]);
                    }
                }
            } else if joins[k].is_some_and(|j| j.space) {
                out.push(' ');
            }
            let s = span(i);
            out.push_str(&self.text[s.start..s.end - cut]);
        }
        if Some(&last) == filled.last() {
            out.push_str(&self.text[span(last).end..]);
        } else if self.text.ends_with('\n') {
            out.push_str(break_);
        }
        out
    }
}

/// Whether a text looks like raw OCR output (FR-014): many lines end in a split word, page
/// numbers follow each other, or there is noise.
pub fn looks_raw(text: &str, format: Format, languages: &Languages) -> bool {
    languages
        .recognise_file(text, format)
        .filter(|l| l.can(Function::Repair))
        .is_some_and(|whole| {
            Lines::classified(text, format, languages, whole).look_raw() == Some(true)
        })
}
