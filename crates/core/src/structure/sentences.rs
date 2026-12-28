//! Sentences by punctuation (R9). What a period, a dash or a space means comes from the
//! [`Language`].

use super::format::Format;
use super::lang::{Language, Words};
use super::{Span, trim};

/// Marks that belong to the sentence they follow.
const CLOSING: &[char] = &[
    '"', '\'', '”', '’', '»', ')', ']', '*', '_', '）', '」', '』',
];

/// Splits `piece` into sentences. A period after an abbreviation or an initial does not end
/// one, and nothing inside verbatim text does.
pub fn split(text: &str, piece: Span, lang: &Language, format: Format) -> Vec<Span> {
    let s = &text[piece.clone()];
    let is_mark = |c: char| lang.end_marks.contains(c) || lang.tight_end_marks.contains(c);
    let mut out = Vec::new();
    let mut push = |a: usize, b: usize| {
        let span = trim(text, piece.start + a..piece.start + b);
        if !span.is_empty() {
            out.push(span);
        }
    };
    let mut start = 0;
    let mut code = false;
    let mut skip_to = 0;
    let mut it = s.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        if i < skip_to {
            continue;
        }
        if format == Format::Org {
            if let Some(end) = org_verbatim(s, i) {
                skip_to = end;
                continue;
            }
        } else if c == '`' {
            code = !code;
        }
        if code || !is_mark(c) {
            continue;
        }
        let mut end = i + c.len_utf8();
        while let Some(&(j, n)) = it.peek().filter(|(_, n)| is_mark(*n)) {
            end = j + n.len_utf8();
            it.next();
        }
        let marks = end;
        while let Some(&(j, n)) = it.peek().filter(|(_, n)| CLOSING.contains(n)) {
            end = j + n.len_utf8();
            it.next();
        }
        let rest = &s[end..];
        let run = &s[i..marks];
        let tight = run.contains(|c| lang.tight_end_marks.contains(c));
        if !tight && !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
            continue;
        }
        let next = rest.trim_start();
        let lower = next.starts_with(char::is_lowercase);
        let goes_on = if run == "." {
            end == marks && is_abbreviation(&s[start..i], next, lang) || lang.lower_goes_on && lower
        } else {
            // "Really?" she asked. / Well… maybe.
            lower && (end > marks || run.contains("..") || run.contains('…'))
        };
        if !(goes_on || lang.speech_dash && after_speech(next)) {
            push(start, end);
            start = end;
        }
    }
    push(start, s.len());
    out
}

/// `— said the man`: a dash and a lower case letter.
fn after_speech(next: &str) -> bool {
    next.strip_prefix(['—', '–', '-'])
        .is_some_and(|r| r.trim_start().starts_with(char::is_lowercase))
}

/// Whether the period after `before` belongs to an abbreviation.
fn is_abbreviation(before: &str, next: &str, lang: &Language) -> bool {
    let words: &Words = &lang.words;
    let word = before
        .rsplit(|c: char| c.is_whitespace() || matches!(c, '(' | '[' | '"' | '“' | '«'))
        .next()
        .unwrap_or("");
    let lower = word.to_lowercase();
    let capital = next.starts_with(char::is_uppercase);
    // Initials: "J. Smith", but "you and I. Then" and "building B. The room". They come
    // first: in some languages the same letter in lower case is an abbreviation.
    let next_word: String = next.chars().take_while(|c| c.is_alphabetic()).collect();
    let mut ch = word.chars();
    let initial = matches!((ch.next(), ch.next()), (Some(c), None) if c.is_uppercase()
        && !lang.not_initials.contains(c));
    if initial && capital && !words.after_initial.contains(&next_word.to_lowercase()) {
        return true;
    }
    if words.abbreviations.contains(&lower) {
        return true;
    }
    // "etc." and "U.S." may also end a sentence: look at the next word.
    let dotted = words.abbreviations_mid.contains(&lower)
        || word.contains('.') && word.split('.').all(|p| p.chars().count() == 1);
    dotted && !capital
}

/// The end of `=verbatim=` or `~code~` in Org text that starts at `at`: the mark stands at
/// the start of a word, and its partner at the end of one on the same line.
pub fn org_verbatim(s: &str, at: usize) -> Option<usize> {
    org_marked(s, at, &['=', '~'])
}

/// The end of a piece between two equal `marks`, for Org text.
pub fn org_marked(s: &str, at: usize, marks: &[char]) -> Option<usize> {
    let mark = s[at..].chars().next().filter(|c| marks.contains(c))?;
    let before = s[..at].chars().next_back();
    if before
        .is_some_and(|c| !c.is_whitespace() && !matches!(c, '(' | '[' | '{' | '"' | '\'' | '-'))
    {
        return None;
    }
    let inside = at + mark.len_utf8();
    let line = s[inside..].split('\n').next().unwrap_or("");
    if line.starts_with(char::is_whitespace) {
        return None;
    }
    line.char_indices()
        .filter(|&(i, c)| c == mark && i > 0)
        .find(|&(i, c)| {
            let after = line[i + c.len_utf8()..].chars().next();
            !line[..i].ends_with(char::is_whitespace)
                && after.is_none_or(|c| !c.is_alphanumeric() && c != mark)
        })
        .map(|(i, c)| inside + i + c.len_utf8())
}
