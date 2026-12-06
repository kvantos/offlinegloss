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
        // HTML is converted to plain text in US3 (T053); until then show it as-is.
        EntryBody::Html { content } | EntryBody::Text { content } => {
            for line in content.lines() {
                let _ = writeln!(out, "  {line}");
            }
        }
    }
    out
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
}
