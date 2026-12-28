//! Other wordings for one place (research R7): one request, and only wordings without new
//! facts are passed on. The rest of the text is never touched (FR-025).

use serde_json::Value;

use super::analyze::{
    Answer, Check, ask_twice, has_digit, has_phrase, json_value, needs_general_model, same_words,
    tokens,
};
use super::en::{self, LanguageRules};
use super::intent::Audience;
use super::prompt;
use super::text::{CharMap, Document, Shape, Span};
use super::{Place, analyze, validate_text};
use crate::cancel::CancelFlag;
use crate::llm::{LlmEngine, LlmError};
use crate::structure::Format;
use crate::{CoreError, Result};

/// Longest place that can be reworded, in characters.
pub const MAX_PLACE_CHARS: usize = 1_000;
pub const MAX_PROBLEM_CHARS: usize = 300;
pub const MAX_WORDINGS: usize = 3;

/// The wordings for one place and how they came about.
#[derive(Debug, Clone, PartialEq)]
pub struct Wordings {
    /// At most three, each a replacement for the whole place.
    pub suggestions: Vec<String>,
    pub answers: Vec<Answer>,
}

/// [`place_in`] a text without a file name.
pub fn place(text: &str, start: usize, end: usize) -> Result<Place> {
    place_in(text, Format::default(), start, end)
}

/// The place that is replaced: `start..end` (characters) widened to whole sentences, because
/// a wording for one word of a sentence often changes the words around it.
pub fn place_in(text: &str, format: Format, start: usize, end: usize) -> Result<Place> {
    validate_text(text)?;
    analyze::validate_length(text)?;
    if start >= end || end > text.chars().count() {
        return Err(CoreError::InvalidInput(
            "the place is not in the text".into(),
        ));
    }
    let map = CharMap::new(text);
    let mut span = map.byte_at(start)..map.byte_at(end);
    let doc = Document::parse(
        text,
        Shape {
            email: true,
            format,
        },
    );
    let touched: Vec<(&Span, &Span)> = doc
        .sentences()
        .map(|(b, s)| (&b.span, &s.span))
        .filter(|(_, s)| s.start < span.end && span.start < s.end)
        .collect();
    if let (Some((first, a)), Some((last, b))) = (touched.first(), touched.last()) {
        if first != last {
            return Err(CoreError::InvalidInput(
                "choose words from one paragraph only".into(),
            ));
        }
        span = span.start.min(a.start)..span.end.max(b.end);
    }
    let quote = &text[span.clone()];
    let chars = quote.chars().count();
    if chars > MAX_PLACE_CHARS {
        return Err(CoreError::InvalidInput(format!(
            "the place has {chars} characters; at most {MAX_PLACE_CHARS} can be reworded"
        )));
    }
    Ok(Place {
        start: map.char_at(span.start),
        end: map.char_at(span.end),
        quote: quote.to_owned(),
    })
}

/// The first place with the words of `quote`, as they are in the text; `None` when they are
/// not there.
pub fn find_quote(text: &str, quote: &str) -> Option<Place> {
    let span = analyze::Quotes::new(text).find(quote).into_iter().next()?;
    let map = CharMap::new(text);
    Some(Place {
        start: map.char_at(span.start),
        end: map.char_at(span.end),
        quote: text[span].to_owned(),
    })
}

pub fn validate_problem(problem: &str) -> Result<()> {
    let chars = problem.chars().count();
    if chars > MAX_PROBLEM_CHARS {
        return Err(CoreError::InvalidInput(format!(
            "the problem has {chars} characters; at most {MAX_PROBLEM_CHARS} are allowed"
        )));
    }
    Ok(())
}

/// Asks for wordings of `place`, which comes from [`place`]. An empty list means that there
/// is no better wording; translation-only models are refused. `needs_fact`: the writer was
/// not precise. Models then like to answer with another vague word ("shortly" for "soon"),
/// so only wordings with a placeholder for the fact count.
pub fn wordings(
    engine: &dyn LlmEngine,
    text: &str,
    place: &Place,
    problem: Option<&str>,
    needs_fact: bool,
    audience: Audience,
    cancel: &CancelFlag,
) -> std::result::Result<Wordings, LlmError> {
    needs_general_model(engine)?;
    let problem = problem
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .unwrap_or("The writer wants a clearer sentence.");
    let (suggestions, answers) = ask_twice(
        engine,
        cancel,
        Check::Wordings,
        prompt::wordings(&place.quote, problem, audience),
        |raw| usable(text, &place.quote, raw),
    )?;
    Ok(Wordings {
        suggestions: suggestions
            .unwrap_or_default()
            .into_iter()
            .filter(|w| !needs_fact || placeholders(w) > placeholders(&place.quote))
            .collect(),
        answers,
    })
}

/// The wordings in an answer that may be shown. `None`: the answer cannot be read.
pub fn usable(text: &str, sentence: &str, raw: &str) -> Option<Vec<String>> {
    let v = json_value(raw, '{', '}')?;
    let mut out: Vec<String> = Vec::new();
    for w in v.get("wordings").and_then(Value::as_array)? {
        let w = w.as_str()?.split_whitespace().collect::<Vec<_>>().join(" ");
        let new = !same_words(&w, sentence) && !out.iter().any(|o| same_words(o, &w));
        if new && is_finished(sentence, &w) && !has_new_fact(en::rules(), text, sentence, &w) {
            out.push(w);
        }
    }
    out.truncate(MAX_WORDINGS);
    Some(out)
}

fn is_finished(sentence: &str, wording: &str) -> bool {
    !tokens(wording).is_empty()
        && wording.matches('[').count() == wording.matches(']').count()
        && (prompt::ends_like_a_sentence(wording) || !prompt::ends_like_a_sentence(sentence))
}

fn placeholders(s: &str) -> usize {
    s.matches('[').count()
}

/// `s` without `[placeholders]`.
fn without_placeholders(s: &str) -> String {
    let mut out = String::new();
    let mut depth = 0usize;
    for c in s.chars() {
        match c {
            '[' => depth += 1,
            ']' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out
}

/// A figure, month, day or name that the writer did not give (FR-024). Figures and dates
/// must be in the sentence itself; names may come from the rest of the text.
fn has_new_fact(lang: &LanguageRules, text: &str, sentence: &str, wording: &str) -> bool {
    let wording = without_placeholders(wording);
    let in_sentence = tokens(sentence);
    let in_text = tokens(text);
    let known = |list: &[(String, Span)], w: &str| list.iter().any(|(k, _)| k == w);
    let new_word = tokens(&wording).iter().any(|(w, span)| {
        if known(&in_sentence, w) {
            return false;
        }
        if has_digit(w) {
            return true;
        }
        let capital = wording[span.clone()].starts_with(char::is_uppercase);
        let before = wording[..span.start].trim_end_matches([' ', '"', '“', '(']);
        let starts_sentence = before.is_empty() || before.ends_with(['.', '?', '!', ':']);
        if lang.months.contains(w) {
            // "May I ask …" and "March" as a verb are not dates.
            return capital && !(starts_sentence && matches!(w.as_str(), "may" | "march"));
        }
        // "I", and the "t" of "Don't", are no names.
        capital && !starts_sentence && w.len() > 1 && !known(&in_text, w)
    });
    new_word
        || lang.time_words.iter().any(|t| {
            let t = std::slice::from_ref(t);
            has_phrase(&wording, t) && !has_phrase(sentence, t)
        })
}
