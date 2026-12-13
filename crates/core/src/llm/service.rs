//! Orchestration over `&dyn LlmEngine` (constitution II): translation (chunked, streamed)
//! and word explanation. Used by the CLI now and by the server in feature 003.

use super::explain::{self, ExplainRequest, Explanation, ExplanationBody};
use super::translate::{self, EntityFilter, ThinkFilter, TranslateRequest, Translation};
use super::{GenEnd, GenInput, GenRequest, LlmEngine, LlmError, PromptFormat, grammar, prompt};
use crate::CoreError;
use crate::cancel::CancelFlag;
use crate::dict::EntryHit;

/// Sampling for translation (research R5).
pub const TRANSLATE_TEMPERATURE: f32 = 0.2;
pub const TRANSLATE_TOP_P: f32 = 0.9;

/// Holds back trailing whitespace until more text follows, so each part's output can be
/// trimmed at the end while it streams.
#[derive(Default)]
struct TrailTrim {
    pending: String,
}

impl TrailTrim {
    fn push(&mut self, text: &str, out: &mut dyn FnMut(&str), acc: &mut String) {
        let keep = text.trim_end().len();
        if keep > 0 {
            let s = std::mem::take(&mut self.pending) + &text[..keep];
            out(&s);
            acc.push_str(&s);
        }
        self.pending.push_str(&text[keep..]);
    }
}

/// Translates `req`, streaming the text to `on_text` as it is produced. Long texts are
/// split into parts of at most `max_part_tokens` input tokens, translated in order and
/// joined with the original separators (FR-015). A `lang_tag` (translation-only) model
/// gets sentence pieces of at most [`translate::SEQ2SEQ_PIECE_TOKENS`] instead, as
/// encoder-decoder requests, greedily (007 research R1, R7). Cancellation returns the
/// partial text with `cancelled: true`.
pub fn translate(
    engine: &dyn LlmEngine,
    req: &TranslateRequest,
    max_part_tokens: usize,
    cancel: &CancelFlag,
    on_text: &mut dyn FnMut(&str),
) -> Result<Translation, LlmError> {
    translate::validate_text(&req.text)?;
    let (from, detected) = translate::source_lang(&req.text, req.from)?;
    if from == req.to {
        return Err(CoreError::InvalidInput(format!("source and target are both {from}")).into());
    }
    let seq2seq = engine.model_info().prompt_format == PromptFormat::LangTag;
    let count = |t: &str| engine.count_tokens(t);
    let parts = if seq2seq {
        translate::split_sentences(&req.text, translate::SEQ2SEQ_PIECE_TOKENS, &count)
    } else {
        translate::split_parts(&req.text, max_part_tokens, &count)
    };
    let mut result = Translation {
        text: String::new(),
        from,
        to: req.to,
        detected,
        model_id: engine.model_info().id.clone(),
        cancelled: false,
        parts: parts.len() as u32,
    };
    for (i, part) in parts.iter().enumerate() {
        if cancel.is_cancelled() {
            result.cancelled = true;
            break;
        }
        let (input, temperature) = if seq2seq {
            (
                GenInput::Seq2Seq(prompt::lang_tag_input(&part.text, req.to)),
                0.0,
            )
        } else {
            (
                GenInput::Chat(prompt::translation_messages(&part.text, from, req.to)),
                TRANSLATE_TEMPERATURE,
            )
        };
        let gen_req = GenRequest {
            input,
            max_tokens: translate::max_output_tokens(engine.count_tokens(&part.text)),
            temperature,
            top_p: TRANSLATE_TOP_P,
            grammar: None,
            json_schema: None,
        };
        let mut think = ThinkFilter::default();
        let mut entities = EntityFilter::default();
        let mut trim = TrailTrim::default();
        let text = &mut result.text;
        let outcome = engine.generate(&gen_req, cancel, &mut |chunk| {
            let mut shown = think.push(chunk);
            if seq2seq {
                shown = entities.push(&shown);
            }
            if !shown.is_empty() {
                trim.push(&shown, on_text, text);
            }
        })?;
        let tail = entities.finish();
        if !tail.is_empty() {
            trim.push(&tail, on_text, text);
        }
        if outcome.end == GenEnd::Cancelled {
            result.cancelled = true;
            break;
        }
        let sep = if seq2seq {
            sentence_sep(&part.sep_after, req.to)
        } else {
            part.sep_after.as_str()
        };
        if i + 1 < parts.len() && !sep.is_empty() {
            on_text(sep);
            result.text.push_str(sep);
        }
    }
    Ok(result)
}

/// Between translated sentences of a `lang_tag` model: paragraph breaks as in the source,
/// otherwise the target's own spacing (one space; none in Chinese), since the source
/// spacing belongs to the source script.
fn sentence_sep(source_sep: &str, to: crate::lang::Lang) -> &str {
    if source_sep.contains('\n') {
        source_sep
    } else if to == crate::lang::Lang::Zh {
        ""
    } else {
        " "
    }
}

/// Sampling for explanations (research R8); the retry is greedy.
pub const EXPLAIN_TEMPERATURE: f32 = 0.2;
pub const EXPLAIN_MAX_TOKENS: u32 = 400;

/// Explains `req.word` with the model. `hits` is the 001 lookup result for the word
/// (shown to the user before this is called); its top entries are given to the model as
/// reference and a resolved headword becomes the base form (FR-018). An answer that is not
/// a valid explanation is retried once greedily, then returned as `Unstructured` (FR-020).
/// Cancellation returns [`LlmError::Cancelled`].
pub fn explain(
    engine: &dyn LlmEngine,
    req: &ExplainRequest,
    hits: &[EntryHit],
    cancel: &CancelFlag,
) -> Result<Explanation, LlmError> {
    let (word, context) = explain::validate(&req.word, req.context.as_deref())?;
    let dictionary = explain::dictionary_hits(hits);
    let from = explain::word_lang(&word, req.from, &dictionary)?;
    let reference = explain::dictionary_reference(&dictionary);
    let messages = prompt::explanation_messages(&prompt::ExplainPrompt {
        word: &word,
        from,
        context: context.as_deref(),
        lang: req.lang,
        base_form: explain::dictionary_lemma(&dictionary),
        dictionary: &reference,
    });
    let mut gen_req = GenRequest {
        input: GenInput::Chat(messages),
        max_tokens: EXPLAIN_MAX_TOKENS,
        temperature: EXPLAIN_TEMPERATURE,
        top_p: TRANSLATE_TOP_P,
        grammar: Some(grammar::explain_gbnf()),
        json_schema: Some(grammar::explain_json_schema()),
    };
    let mut raw = String::new();
    let mut body = None;
    for attempt in 0..2 {
        if attempt == 1 {
            gen_req.temperature = 0.0;
        }
        let outcome = engine.generate(&gen_req, cancel, &mut |_| {})?;
        if outcome.end == GenEnd::Cancelled || cancel.is_cancelled() {
            return Err(LlmError::Cancelled);
        }
        if !outcome.text.trim().is_empty() || raw.is_empty() {
            raw = outcome.text;
        }
        if let Ok(mut s) = explain::parse(&raw) {
            explain::apply_dictionary_lemma(&mut s, &dictionary);
            // FR-019: meaning in context only when there is a context.
            if context.is_none() {
                s.meaning_in_context = None;
            }
            body = Some(ExplanationBody::Structured(s));
            break;
        }
    }
    let body = body.unwrap_or_else(|| ExplanationBody::Unstructured {
        text: explain::unstructured_text(&raw),
    });
    Ok(Explanation {
        word,
        context,
        lang: req.lang,
        from,
        model_id: engine.model_info().id.clone(),
        backed_by_dictionary: !dictionary.is_empty(),
        dictionary,
        body,
    })
}
