//! Translation rules (contracts/cli.md `translate`): input limits, source detection, target
//! resolution, chunking of long texts (research R11, R12) and the `<think>` stream filter.

use serde::Serialize;

use crate::lang::{self, Lang};
use crate::{CoreError, Result};

/// Longest accepted input (spec assumption "Translation length").
pub const MAX_INPUT_CHARS: usize = 10_000;

/// A translation request (data-model.md §5 TranslateRequest).
#[derive(Debug, Clone, PartialEq)]
pub struct TranslateRequest {
    pub text: String,
    /// Source language; `None` = detect.
    pub from: Option<Lang>,
    pub to: Lang,
}

/// A translation result (data-model.md §5 Translation).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Translation {
    pub text: String,
    pub from: Lang,
    pub to: Lang,
    /// The source language was detected (not given).
    pub detected: bool,
    pub model_id: String,
    pub cancelled: bool,
    pub parts: u32,
}

/// Empty and over-long input are usage errors, checked before any model is loaded.
pub fn validate_text(text: &str) -> Result<()> {
    if text.trim().is_empty() {
        return Err(CoreError::InvalidInput("text must not be empty".into()));
    }
    let n = text.chars().count();
    if n > MAX_INPUT_CHARS {
        return Err(CoreError::InvalidInput(format!(
            "text is too long: {n} characters, the limit is {MAX_INPUT_CHARS}; translate it \
             in smaller pieces"
        )));
    }
    Ok(())
}

/// Source language: given, or the dominant script of the text. Returns (lang, detected).
pub fn source_lang(text: &str, from: Option<Lang>) -> Result<(Lang, bool)> {
    if let Some(l) = from {
        return Ok((l, false));
    }
    lang::dominant_lang(text).map(|l| (l, true)).ok_or_else(|| {
        CoreError::InvalidInput(
            "cannot detect the source language (no letters); use --from zh|en|ru".into(),
        )
    })
}

/// Target language: given (must differ from the source), else the default target; when the
/// default equals the source, English (or Russian when the default is English).
pub fn target_lang(given: Option<Lang>, source: Lang, default: Lang) -> Result<Lang> {
    match given {
        Some(t) if t == source => Err(CoreError::InvalidInput(format!(
            "source and target are both {t}"
        ))),
        Some(t) => Ok(t),
        None if default != source => Ok(default),
        None if source == Lang::En => Ok(Lang::Ru),
        None => Ok(Lang::En),
    }
}

/// One piece of the input translated by one request, followed by the separator that
/// followed it in the original (restored between translated parts).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub text: String,
    pub sep_after: String,
}

/// Splits `text` at blank lines into paragraphs with their separators: a separator is a
/// maximal run of whitespace containing at least two line breaks.
fn paragraphs(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut para_start = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if !c.is_whitespace() {
            continue;
        }
        let mut end = i + c.len_utf8();
        let mut newlines = usize::from(c == '\n');
        while let Some(&(j, d)) = chars.peek() {
            if !d.is_whitespace() {
                break;
            }
            newlines += usize::from(d == '\n');
            end = j + d.len_utf8();
            chars.next();
        }
        if newlines >= 2 && i > para_start {
            out.push((text[para_start..i].to_owned(), text[i..end].to_owned()));
            para_start = end;
        }
    }
    if para_start < text.len() {
        let p = &text[para_start..];
        let keep = p.trim_end().len();
        out.push((p[..keep].to_owned(), p[keep..].to_owned()));
    }
    out
}

/// Splits a paragraph after sentence ends (`。！？.!?…`), keeping following spaces with
/// the sentence.
fn sentences(para: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut chars = para.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if matches!(c, '。' | '！' | '？' | '.' | '!' | '?' | '…') {
            // Include closing punctuation and quotes, then spaces.
            let mut end = i + c.len_utf8();
            while let Some(&(j, d)) = chars.peek() {
                if matches!(
                    d,
                    '.' | '!' | '?' | '…' | '"' | '»' | '”' | '’' | ')' | '）' | '」'
                ) {
                    end = j + d.len_utf8();
                    chars.next();
                } else {
                    break;
                }
            }
            while let Some(&(j, d)) = chars.peek() {
                if d.is_whitespace() {
                    end = j + d.len_utf8();
                    chars.next();
                } else {
                    break;
                }
            }
            if end < para.len() {
                out.push(&para[start..end]);
                start = end;
            }
        }
    }
    if start < para.len() {
        out.push(&para[start..]);
    }
    out
}

/// Splits `text` (trimmed) into parts of at most `max_tokens` input tokens (research R12):
/// consecutive paragraphs are grouped; a paragraph above the limit is split at sentence
/// ends. A single sentence above the limit stays one part.
pub fn split_parts(text: &str, max_tokens: usize, count: &dyn Fn(&str) -> usize) -> Vec<Part> {
    let mut parts: Vec<Part> = Vec::new();
    let mut cur = String::new();
    let mut cur_sep = String::new();
    let mut cur_tokens = 0;
    let flush = |parts: &mut Vec<Part>, cur: &mut String, cur_sep: &mut String, n: &mut usize| {
        if !cur.is_empty() {
            parts.push(Part {
                text: std::mem::take(cur),
                sep_after: std::mem::take(cur_sep),
            });
            *n = 0;
        }
    };
    for (para, sep) in paragraphs(text.trim()) {
        let t = count(&para);
        if t > max_tokens {
            flush(&mut parts, &mut cur, &mut cur_sep, &mut cur_tokens);
            let mut piece = String::new();
            let mut piece_tokens = 0;
            for s in sentences(&para) {
                let st = count(s);
                if !piece.is_empty() && piece_tokens + st > max_tokens {
                    let keep = piece.trim_end().len();
                    let tail = piece.split_off(keep);
                    parts.push(Part {
                        text: piece,
                        sep_after: tail,
                    });
                    piece = String::new();
                    piece_tokens = 0;
                }
                piece.push_str(s);
                piece_tokens += st;
            }
            parts.push(Part {
                text: piece,
                sep_after: sep,
            });
            continue;
        }
        if !cur.is_empty() && cur_tokens + t > max_tokens {
            flush(&mut parts, &mut cur, &mut cur_sep, &mut cur_tokens);
        }
        if !cur.is_empty() {
            cur.push_str(&std::mem::take(&mut cur_sep));
        }
        cur.push_str(&para);
        cur_sep = sep;
        cur_tokens += t;
    }
    flush(&mut parts, &mut cur, &mut cur_sep, &mut cur_tokens);
    if let Some(last) = parts.last_mut() {
        last.sep_after.clear();
    }
    parts
}

/// Context length for `lang_tag` (translation-only) models (007 research R1).
pub const SEQ2SEQ_CONTEXT: u32 = 1024;

/// Input tokens of one piece for a `lang_tag` model (007 research R7).
pub const SEQ2SEQ_PIECE_TOKENS: usize = 200;

/// Splits `text` (trimmed) for a sentence-level `lang_tag` model (007 research R7): one
/// sentence per piece (split at `。！？.!?`; MADLAD drops sentences when given several);
/// a sentence above `max_tokens` is cut at the limit (at a space where there is one).
/// Separators, including paragraph breaks, are kept in `sep_after`.
pub fn split_sentences(text: &str, max_tokens: usize, count: &dyn Fn(&str) -> usize) -> Vec<Part> {
    let mut parts: Vec<Part> = Vec::new();
    let push = |parts: &mut Vec<Part>, piece: &str, sep: String| {
        let keep = piece.trim_end().len();
        parts.push(Part {
            text: piece[..keep].to_owned(),
            sep_after: format!("{}{sep}", &piece[keep..]),
        });
    };
    for (para, sep) in paragraphs(text.trim()) {
        let sents = sentences(&para);
        let last = sents.len().saturating_sub(1);
        for (i, s) in sents.into_iter().enumerate() {
            let mut rest = s;
            while count(rest.trim_end()) > max_tokens {
                let cut = cut_at_limit(rest, max_tokens, count);
                push(&mut parts, &rest[..cut], String::new());
                rest = &rest[cut..];
            }
            let sep_after = if i == last {
                sep.clone()
            } else {
                String::new()
            };
            push(&mut parts, rest, sep_after);
        }
    }
    if let Some(last) = parts.last_mut() {
        last.sep_after.clear();
    }
    parts
}

/// The longest prefix of `s` within `max_tokens` (at least one character), ending after a
/// space when the prefix has one.
fn cut_at_limit(s: &str, max_tokens: usize, count: &dyn Fn(&str) -> usize) -> usize {
    let bounds: Vec<usize> = s
        .char_indices()
        .map(|(i, _)| i)
        .skip(1)
        .chain([s.len()])
        .collect();
    // Largest boundary whose prefix fits (counts grow with the prefix).
    let (mut lo, mut hi) = (0usize, bounds.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if count(s[..bounds[mid - 1]].trim_end()) <= max_tokens {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let end = if lo == 0 { bounds[0] } else { bounds[lo - 1] };
    match s[..end].rfind(char::is_whitespace) {
        Some(i) if i > 0 && !s[..i].trim().is_empty() => {
            i + s[i..].chars().next().map_or(1, char::len_utf8)
        }
        _ => end,
    }
}

const ENTITIES: [(&str, &str); 5] = [
    ("&lt;", "<"),
    ("&gt;", ">"),
    ("&amp;", "&"),
    ("&quot;", "\""),
    ("&#39;", "'"),
];

/// Decodes the five basic HTML entities MADLAD sometimes produces (007 research R1
/// "Post-processing"); everything else is kept as is.
pub fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        match ENTITIES.iter().find(|(e, _)| rest.starts_with(e)) {
            Some((e, c)) => {
                out.push_str(c);
                rest = &rest[e.len()..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Streaming [`decode_entities`]: holds back a trailing `&…` that may still become an
/// entity.
#[derive(Debug, Default)]
pub struct EntityFilter {
    pending: String,
}

impl EntityFilter {
    pub fn push(&mut self, chunk: &str) -> String {
        self.pending.push_str(chunk);
        let hold = match self.pending.rfind('&') {
            Some(i) => {
                let tail = &self.pending[i..];
                if ENTITIES
                    .iter()
                    .any(|(e, _)| e.starts_with(tail) && e.len() > tail.len())
                {
                    i
                } else {
                    self.pending.len()
                }
            }
            None => self.pending.len(),
        };
        let rest = self.pending.split_off(hold);
        let done = std::mem::replace(&mut self.pending, rest);
        decode_entities(&done)
    }

    pub fn finish(&mut self) -> String {
        decode_entities(&std::mem::take(&mut self.pending))
    }
}

/// Output budget of one part: stops endless repetition (spec edge case, research R5).
pub fn max_output_tokens(input_tokens: usize) -> u32 {
    (2 * input_tokens + 64).min(u32::MAX as usize) as u32
}

/// Streaming filter that drops a leading `<think>…</think>` block and leading whitespace
/// from a model's output (research R7).
#[derive(Debug, Default)]
pub struct ThinkFilter {
    held: String,
    passing: bool,
}

impl ThinkFilter {
    /// Feeds generated text; returns what can be shown now.
    pub fn push(&mut self, chunk: &str) -> String {
        if self.passing {
            return chunk.to_owned();
        }
        self.held.push_str(chunk);
        let t = self.held.trim_start();
        if t.is_empty() || "<think>".starts_with(t) {
            return String::new();
        }
        if let Some(rest) = t.strip_prefix("<think>") {
            match rest.find("</think>") {
                Some(end) => {
                    let after = rest[end + "</think>".len()..].trim_start().to_owned();
                    self.held.clear();
                    if after.is_empty() {
                        // Still skipping whitespace after the block.
                        return String::new();
                    }
                    self.passing = true;
                    return after;
                }
                None => return String::new(),
            }
        }
        self.passing = true;
        let out = t.to_owned();
        self.held.clear();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(s: &str) -> usize {
        s.split_whitespace().count()
    }

    #[test]
    fn paragraphs_keep_separators() {
        let p = paragraphs("A1\nA2\n\nB\n\n\nC");
        assert_eq!(
            p,
            [
                ("A1\nA2".to_owned(), "\n\n".to_owned()),
                ("B".to_owned(), "\n\n\n".to_owned()),
                ("C".to_owned(), String::new()),
            ]
        );
        let p = paragraphs("A\r\n\r\nB");
        assert_eq!(p[0], ("A".to_owned(), "\r\n\r\n".to_owned()));
    }

    #[test]
    fn sentence_split() {
        assert_eq!(sentences("One. Two! Three"), ["One. ", "Two! ", "Three"]);
        assert_eq!(sentences("我来了。你呢？好"), ["我来了。", "你呢？", "好"]);
        assert_eq!(
            sentences("Он сказал: «Да!» Потом ушёл."),
            ["Он сказал: «Да!» ", "Потом ушёл."]
        );
    }

    #[test]
    fn groups_paragraphs_up_to_the_limit() {
        let text = "a b c\n\nd e f\n\ng h i";
        let parts = split_parts(text, 6, &words);
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].text, "a b c\n\nd e f");
        assert_eq!(parts[0].sep_after, "\n\n");
        assert_eq!(parts[1].text, "g h i");
        assert_eq!(parts[1].sep_after, "");
        assert_eq!(split_parts(text, 100, &words).len(), 1);
    }

    #[test]
    fn oversized_paragraph_splits_at_sentences() {
        let text = "One two three. Four five six. Seven eight.\n\nNext para.";
        let parts = split_parts(text, 4, &words);
        let texts: Vec<_> = parts.iter().map(|p| p.text.as_str()).collect();
        assert_eq!(
            texts,
            [
                "One two three.",
                "Four five six.",
                "Seven eight.",
                "Next para."
            ]
        );
        assert_eq!(parts[0].sep_after, " ");
        assert_eq!(parts[2].sep_after, "\n\n");
        // Joining text + separators restores the input.
        let joined: String = parts
            .iter()
            .map(|p| format!("{}{}", p.text, p.sep_after))
            .collect();
        assert_eq!(joined, text);
    }

    #[test]
    fn language_rules() {
        assert!(validate_text("  \n ").is_err());
        assert!(validate_text(&"я".repeat(MAX_INPUT_CHARS)).is_ok());
        let e = validate_text(&"я".repeat(MAX_INPUT_CHARS + 1)).unwrap_err();
        assert!(e.to_string().contains("10000"));

        assert_eq!(source_lang("Я читаю", None).unwrap(), (Lang::Ru, true));
        assert_eq!(
            source_lang("Я читаю", Some(Lang::Zh)).unwrap(),
            (Lang::Zh, false)
        );
        assert!(source_lang("123", None).is_err());

        assert_eq!(
            target_lang(Some(Lang::Zh), Lang::Ru, Lang::En).unwrap(),
            Lang::Zh
        );
        let e = target_lang(Some(Lang::Ru), Lang::Ru, Lang::En).unwrap_err();
        assert_eq!(
            e.to_string(),
            "invalid input: source and target are both ru"
        );
        assert_eq!(target_lang(None, Lang::Zh, Lang::Ru).unwrap(), Lang::Ru);
        assert_eq!(target_lang(None, Lang::Ru, Lang::Ru).unwrap(), Lang::En);
        assert_eq!(target_lang(None, Lang::En, Lang::En).unwrap(), Lang::Ru);
        assert_eq!(max_output_tokens(10), 84);
    }

    #[test]
    fn think_filter() {
        let mut f = ThinkFilter::default();
        let out: String = ["<thi", "nk>\nhmm", "</think>", "\n\n", "Привет", " мир"]
            .iter()
            .map(|c| f.push(c))
            .collect();
        assert_eq!(out, "Привет мир");

        let mut f = ThinkFilter::default();
        let out: String = ["\n", "Hello", " <think> is text"]
            .iter()
            .map(|c| f.push(c))
            .collect();
        assert_eq!(out, "Hello <think> is text");
    }
}
