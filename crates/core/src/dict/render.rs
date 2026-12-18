//! Plain-text rendering of entries for terminals.

use std::fmt::Write as _;

use super::{Entry, EntryBody};

/// Renders an entry: a header line (headword, pronunciation, part of speech)
/// followed by the body indented by two spaces.
pub fn entry_to_text(entry: &Entry) -> String {
    let mut out = entry.headword.clone();
    if !entry.variants.is_empty() {
        let _ = write!(out, " ({})", entry.variants.join(", "));
    }
    if let Some(pron) = entry.pron.as_deref().filter(|p| *p != entry.headword) {
        let _ = write!(out, "  {pron}");
    }
    if let Some(pos) = &entry.pos {
        let _ = write!(out, "  {pos}");
    }
    out.push('\n');
    out.push_str(&body_to_text(&entry.body));
    out
}

/// Renders a body, each line indented by two spaces.
pub fn body_to_text(body: &EntryBody) -> String {
    let mut out = String::new();
    match body {
        EntryBody::Structured { senses, notes } => {
            for (i, sense) in senses.iter().enumerate() {
                let tags = if sense.tags.is_empty() {
                    String::new()
                } else {
                    format!("({}) ", sense.tags.join(", "))
                };
                let _ = writeln!(out, "  {}. {tags}{}", i + 1, sense.gloss);
                for ex in &sense.examples {
                    match &ex.translation {
                        Some(t) => {
                            let _ = writeln!(out, "     {} — {t}", ex.text);
                        }
                        None => {
                            let _ = writeln!(out, "     {}", ex.text);
                        }
                    }
                }
            }
            if let Some(notes) = notes {
                let _ = writeln!(out, "  {notes}");
            }
        }
        EntryBody::Html { content } => indent(&mut out, &html_to_text(content)),
        EntryBody::Text { content } => indent(&mut out, content),
    }
    out
}

/// Line width used when converting HTML; long lines are wrapped by the terminal.
const HTML_WIDTH: usize = 100;

/// Converts an HTML article to plain text: markup removed, line breaks kept,
/// no link footnotes. Unparseable markup falls back to the raw content.
pub fn html_to_text(html: &str) -> String {
    let text = html2text::config::with_decorator(html2text::render::TrivialDecorator::new())
        .link_footnotes(false)
        .string_from_read(html.as_bytes(), HTML_WIDTH)
        .unwrap_or_else(|_| html.to_owned());
    // Trailing spaces from table/line padding and surplus blank lines.
    let mut lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    lines.dedup_by(|a, b| a.is_empty() && b.is_empty());
    lines.join("\n").trim_matches('\n').to_owned()
}

fn indent(out: &mut String, text: &str) {
    for line in text.lines() {
        if line.is_empty() {
            out.push('\n');
        } else {
            let _ = writeln!(out, "  {line}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dict::{Example, Sense};

    #[test]
    fn structured_layout() {
        let e = Entry {
            headword: "книга".into(),
            variants: vec![],
            pron: Some("кни́га".into()),
            pos: Some("noun".into()),
            body: EntryBody::Structured {
                senses: vec![Sense {
                    gloss: "book".into(),
                    tags: vec![],
                    synonyms: vec![],
                    examples: vec![Example {
                        text: "Я читаю книгу.".into(),
                        translation: Some("I am reading a book.".into()),
                    }],
                }],
                notes: None,
            },
        };
        assert_eq!(
            entry_to_text(&e),
            "книга  кни́га  noun\n  1. book\n     Я читаю книгу. — I am reading a book.\n"
        );
    }

    #[test]
    fn html_is_plain_text_with_line_breaks() {
        let t = html_to_text(
            "<b>книга</b> <i>ж.</i><br>1) book<br/>2) <a href=\"bword://том\">volume</a>\n<p>&laquo;x&raquo;</p>",
        );
        assert_eq!(t, "книга ж.\n1) book\n2) volume\n\n«x»");
    }

    #[test]
    fn text_passthrough_is_indented() {
        assert_eq!(
            body_to_text(&EntryBody::Text {
                content: "a\n\nb".into()
            }),
            "  a\n\n  b\n"
        );
    }
}
