//! The kinds of files (FR-025): every line gets a [`Role`], and everything after this step
//! works on roles, so that a table or a heading means the same in every format
//! (specs/011-text-structure data-model §3).

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::{Span, trim};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase", try_from = "String")]
pub enum Format {
    /// Read like Markdown: notes often have its marks without being named so.
    Plain,
    #[default]
    Markdown,
    Org,
}

impl Format {
    pub const ALL: [Format; 3] = [Format::Plain, Format::Markdown, Format::Org];

    pub fn as_str(self) -> &'static str {
        match self {
            Format::Plain => "plain",
            Format::Markdown => "markdown",
            Format::Org => "org",
        }
    }

    /// By the ending of the file name; `None` when it says nothing. The content is never
    /// used: `*` and `#` mean different things in Markdown and Org (R10).
    pub fn of_file(path: &Path) -> Option<Format> {
        let ending = path.extension()?.to_str()?.to_ascii_lowercase();
        match ending.as_str() {
            "org" => Some(Format::Org),
            "md" | "markdown" => Some(Format::Markdown),
            "txt" | "text" => Some(Format::Plain),
            _ => None,
        }
    }
}

impl std::str::FromStr for Format {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        let name = s.trim().to_lowercase();
        Format::ALL
            .into_iter()
            .find(|f| f.as_str() == name)
            .ok_or_else(|| {
                let known: Vec<_> = Format::ALL.iter().map(|f| f.as_str()).collect();
                format!("unknown format '{s}' (known: {})", known.join(", "))
            })
    }
}

impl TryFrom<String> for Format {
    type Error = String;

    fn try_from(s: String) -> Result<Self, String> {
        s.parse()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Role {
    Blank,
    /// `level` marks before the `words` of a heading.
    Heading {
        level: usize,
        words: Span,
    },
    /// The first line of a list item; `words` follow its marker.
    Item {
        words: Span,
    },
    Quote,
    /// Code, tables, properties, comments: never checked, joined or taken out.
    Fixed,
    Text,
}

/// One line without its line break, trimmed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub span: Span,
    /// Bytes of white space before the first character.
    pub indent: usize,
    pub role: Role,
    /// Begins a block even when the line before it has the same role.
    pub starts: bool,
}

impl Line {
    pub fn text<'a>(&self, text: &'a str) -> &'a str {
        &text[self.span.clone()]
    }

    pub fn is_blank(&self) -> bool {
        self.role == Role::Blank
    }
}

/// The lines of `text` with their roles.
pub fn lines(text: &str, format: Format) -> Vec<Line> {
    let mut out = Vec::new();
    let mut at = 0;
    for l in text.split_inclusive('\n') {
        let span = trim(text, at..at + l.len());
        out.push(Line {
            indent: span.start - at,
            role: if span.is_empty() {
                Role::Blank
            } else {
                Role::Text
            },
            starts: false,
            span,
        });
        at += l.len();
    }
    match format {
        Format::Plain | Format::Markdown => markdown(text, &mut out),
        Format::Org => org(text, &mut out),
    }
    out
}

fn markdown(text: &str, lines: &mut [Line]) {
    let mut fence: Option<&str> = None;
    let mut table = false;
    for l in lines {
        let s = l.text(text);
        let was_table = std::mem::take(&mut table);
        if let Some(f) = fence {
            l.role = Role::Fixed;
            if s.starts_with(f) {
                fence = None;
            }
        } else if let Some(f) = ["```", "~~~"].into_iter().find(|f| s.starts_with(f)) {
            fence = Some(f);
            l.role = Role::Fixed;
            l.starts = true;
        } else if s.starts_with('>') {
            l.role = Role::Quote;
        } else if s.starts_with('|') {
            l.role = Role::Fixed;
            l.starts = !was_table;
            table = true;
        } else if let Some((level, words)) = heading(text, &l.span, '#') {
            l.role = Role::Heading { level, words };
        } else if let Some(n) = list_marker(s) {
            l.role = Role::Item {
                words: l.span.start + n..l.span.end,
            };
        }
    }
}

/// `## Words`: a run of `mark`, white space, words.
fn heading(text: &str, line: &Span, mark: char) -> Option<(usize, Span)> {
    let s = &text[line.clone()];
    let level = s.len() - s.trim_start_matches(mark).len();
    (level > 0 && s[level..].starts_with([' ', '\t']))
        .then(|| (level, trim(text, line.start + level..line.end)))
}

/// Length of a list marker with the space after it: `- `, `* `, `• `, `1. `, `b) `.
fn list_marker(s: &str) -> Option<usize> {
    let marker = s.split(char::is_whitespace).next()?;
    let rest = &s[marker.len()..];
    let body = rest.trim_start();
    if body.is_empty() {
        return None;
    }
    let letter = || {
        marker
            .strip_suffix(')')
            .is_some_and(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_lowercase())
    };
    (matches!(marker, "-" | "*" | "+" | "•" | "–" | "—") || is_numbered(marker) || letter())
        .then(|| s.len() - body.len())
}

/// `1.` or `12)`.
fn is_numbered(marker: &str) -> bool {
    marker
        .strip_suffix(['.', ')'])
        .is_some_and(|n| !n.is_empty() && n.len() <= 3 && n.bytes().all(|b| b.is_ascii_digit()))
}

// ------------------------------------------------------------------ Org

/// What ends an open block of lines.
enum Open {
    /// `#+BEGIN_…`: its name in lower case.
    Block { end: String, inside: Role },
    /// `:PROPERTIES:`
    Drawer,
}

/// `text` after `prefix`, whatever its capitals.
fn after<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &text[prefix.len()..])
}

/// `:PROPERTIES:`, alone on its line.
fn is_drawer(s: &str) -> bool {
    s.len() > 2
        && s.strip_prefix(':')
            .and_then(|r| r.strip_suffix(':'))
            .is_some_and(|name| {
                name.chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))
            })
}

fn org(text: &str, lines: &mut [Line]) {
    let mut todo: Vec<String> = ["TODO", "DONE"].map(str::to_owned).to_vec();
    for l in lines.iter() {
        for key in ["#+TODO:", "#+SEQ_TODO:", "#+TYP_TODO:"] {
            // `NEXT(n) | DONE`
            let words = after(l.text(text), key).unwrap_or_default();
            todo.extend(
                words
                    .split_whitespace()
                    .map(|w| w.split('(').next().unwrap_or(w))
                    .filter(|w| *w != "|" && !w.is_empty())
                    .map(str::to_owned),
            );
        }
    }
    let mut open: Option<Open> = None;
    let mut table = false;
    for i in 0..lines.len() {
        let s = lines[i].text(text);
        let was_table = std::mem::take(&mut table);
        let (role, starts) = match &open {
            Some(Open::Block { end, inside }) => {
                if after(s, "#+end_").is_some_and(|r| r.trim().eq_ignore_ascii_case(end)) {
                    let quote = *inside == Role::Quote;
                    open = None;
                    (Role::Fixed, quote)
                } else if *inside == Role::Quote && s.is_empty() {
                    (Role::Blank, false)
                } else {
                    (inside.clone(), false)
                }
            }
            Some(Open::Drawer) => {
                if s.eq_ignore_ascii_case(":end:") {
                    open = None;
                }
                (Role::Fixed, false)
            }
            None if s.is_empty() => (Role::Blank, false),
            None if s.starts_with('|') => {
                table = true;
                (Role::Fixed, !was_table)
            }
            None => {
                if let Some(rest) = after(s, "#+begin_") {
                    let name = rest.split_whitespace().next().unwrap_or("").to_lowercase();
                    open = Some(Open::Block {
                        inside: if name == "quote" {
                            Role::Quote
                        } else {
                            Role::Fixed
                        },
                        end: name,
                    });
                    (Role::Fixed, true)
                } else if is_drawer(s) && drawer_ends(text, &lines[i + 1..]) {
                    open = Some(Open::Drawer);
                    (Role::Fixed, true)
                } else if is_fixed(s) {
                    (Role::Fixed, true)
                } else if let Some((level, words)) =
                    heading(text, &lines[i].span, '*').filter(|_| lines[i].indent == 0)
                {
                    let words = org_title(text, words, &todo);
                    (Role::Heading { level, words }, false)
                } else if let Some(n) = org_marker(s) {
                    let l = &lines[i].span;
                    (
                        Role::Item {
                            words: l.start + n..l.end,
                        },
                        false,
                    )
                } else {
                    (Role::Text, false)
                }
            }
        };
        lines[i].role = role;
        lines[i].starts = starts;
    }
}

/// Whether `:END:` comes before the next heading; else `:words:` is text.
fn drawer_ends(text: &str, rest: &[Line]) -> bool {
    rest.iter()
        .map(|l| (l.indent, l.text(text)))
        .take_while(|(indent, s)| !(*indent == 0 && s.starts_with("* ")))
        .any(|(_, s)| s.eq_ignore_ascii_case(":end:"))
}

/// Keywords, comments, fixed-width lines, planning lines and rules.
fn is_fixed(s: &str) -> bool {
    let keyword = || {
        s.strip_prefix("#+")
            .and_then(|r| r.split_once(':'))
            .is_some_and(|(k, _)| {
                // `#+attr_html:`, `#+caption[short]:`, `#+results[hash]:`
                let k = k.split('[').next().unwrap_or(k);
                !k.is_empty()
                    && k.chars()
                        .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-'))
            })
    };
    s == "#"
        || s.starts_with("# ")
        || s == ":"
        || s.starts_with(": ")
        || keyword()
        || ["SCHEDULED:", "DEADLINE:", "CLOSED:", "CLOCK:"]
            .iter()
            .any(|k| s.starts_with(k))
        || s.len() >= 5 && s.bytes().all(|b| b == b'-')
}

/// The marker of a list item. A `*` at the start of a line is a heading, so this is asked
/// after it.
fn org_marker(s: &str) -> Option<usize> {
    let marker = s.split(char::is_whitespace).next()?;
    let body = s[marker.len()..].trim_start();
    (!body.is_empty() && (matches!(marker, "-" | "+" | "*") || is_numbered(marker)))
        .then(|| s.len() - body.len())
}

/// The words of `TODO [#A] The words :tag:other:`.
fn org_title(text: &str, words: Span, todo: &[String]) -> Span {
    let mut span = words;
    let first = |s: &str| s.split_whitespace().next().unwrap_or("").to_owned();
    let word = first(&text[span.clone()]);
    if todo.contains(&word) {
        span = trim(text, span.start + word.len()..span.end);
    }
    let word = first(&text[span.clone()]);
    if word.len() == 4 && word.starts_with("[#") && word.ends_with(']') {
        span = trim(text, span.start + word.len()..span.end);
    }
    let s = &text[span.clone()];
    let last = s.rsplit(char::is_whitespace).next().unwrap_or("");
    let tags = last.len() > 2
        && last.len() < s.len()
        && last.starts_with(':')
        && last.ends_with(':')
        && last
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, ':' | '_' | '@' | '#' | '%'));
    if tags {
        span = trim(text, span.start..span.end - last.len());
    }
    span
}
