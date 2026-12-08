//! Prompts (constitution II: prompts exist only here). `PROMPT_VERSION` is recorded with
//! every AI history item and evaluation report (FR-027); change it whenever a prompt
//! changes.

use super::ChatMessage;
use crate::lang::Lang;

pub const PROMPT_VERSION: u32 = 1;

/// Language name used inside prompts.
pub fn lang_name(l: Lang) -> &'static str {
    match l {
        Lang::Zh => "Simplified Chinese",
        Lang::En => "English",
        Lang::Ru => "Russian",
    }
}

/// Messages for translating one part of a text (research R5, FR-014).
pub fn translation_messages(text: &str, from: Lang, to: Lang) -> Vec<ChatMessage> {
    vec![
        ChatMessage::system(format!(
            "You are a professional translator. Translate the user's text from {} to {}. \
             Output only the translation, nothing else: no notes, no explanations, no \
             quotation marks around it. Keep the paragraph breaks and line breaks of the \
             original.",
            lang_name(from),
            lang_name(to)
        )),
        ChatMessage::user(text),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(msgs: &[ChatMessage]) -> String {
        msgs.iter()
            .map(|m| format!("[{}]\n{}", m.role.as_str(), m.content))
            .collect::<Vec<_>>()
            .join("\n\n")
    }

    #[test]
    fn translation_prompts_all_directions() {
        let mut all = String::new();
        for from in Lang::ALL {
            for to in Lang::ALL {
                if from != to {
                    all.push_str(&format!("=== {from} → {to}\n"));
                    all.push_str(&render(&translation_messages("TEXT", from, to)));
                    all.push_str("\n\n");
                }
            }
        }
        insta::assert_snapshot!(all);
    }

    #[test]
    fn translation_prompt_keeps_paragraphs_verbatim() {
        let text = "Первый абзац.\n\nВторой абзац.";
        let msgs = translation_messages(text, Lang::Ru, Lang::En);
        insta::assert_snapshot!(render(&msgs));
        assert_eq!(PROMPT_VERSION, 1);
    }
}
