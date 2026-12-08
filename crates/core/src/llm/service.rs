//! Orchestration over `&dyn LlmEngine` (constitution II): translation (chunked, streamed)
//! and word explanation. Used by the CLI now and by the server in feature 003.

use super::translate::{self, ThinkFilter, TranslateRequest, Translation};
use super::{GenEnd, GenRequest, LlmEngine, LlmError, prompt};
use crate::CoreError;
use crate::cancel::CancelFlag;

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
/// joined with the original separators (FR-015). Cancellation returns the partial text
/// with `cancelled: true`.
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
    let parts = translate::split_parts(&req.text, max_part_tokens, &|t| engine.count_tokens(t));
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
        let gen_req = GenRequest {
            messages: prompt::translation_messages(&part.text, from, req.to),
            max_tokens: translate::max_output_tokens(engine.count_tokens(&part.text)),
            temperature: TRANSLATE_TEMPERATURE,
            top_p: TRANSLATE_TOP_P,
            grammar: None,
            json_schema: None,
        };
        let mut think = ThinkFilter::default();
        let mut trim = TrailTrim::default();
        let text = &mut result.text;
        let outcome = engine.generate(&gen_req, cancel, &mut |chunk| {
            let shown = think.push(chunk);
            if !shown.is_empty() {
                trim.push(&shown, on_text, text);
            }
        })?;
        if outcome.end == GenEnd::Cancelled {
            result.cancelled = true;
            break;
        }
        if i + 1 < parts.len() && !part.sep_after.is_empty() {
            on_text(&part.sep_after);
            result.text.push_str(&part.sep_after);
        }
    }
    Ok(result)
}
