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
/// Input of a `lang_tag` (translation-only) model: MADLAD's target tag, a space and the
/// text; no system prompt, no chat template (specs/007-model-choices research R1).
pub fn lang_tag_input(text: &str, to: Lang) -> String {
    format!("<2{}> {text}", to.as_str())
}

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

/// What the explanation prompt needs besides the word (research R8).
#[derive(Debug, Clone, Copy)]
pub struct ExplainPrompt<'a> {
    pub word: &'a str,
    /// Language of the word.
    pub from: Lang,
    pub context: Option<&'a str>,
    /// Explanation language.
    pub lang: Lang,
    /// Base form when the dictionary resolved an inflected form.
    pub base_form: Option<&'a str>,
    /// Dictionary entries as text (top hits, already truncated).
    pub dictionary: &'a [String],
}

const EXPLAIN_SYSTEM: &str = "You are a language tutor for learners of Chinese, English and \
Russian. Explain the word the user gives you. Use the dictionary entries, when there are any, \
as the reference for its meanings and do not contradict them. Answer with one JSON object with \
these keys:
- lemma: the base (dictionary) form of the word
- pos: its part of speech
- pronunciation: IPA for Russian and English words, pinyin with tone marks for Chinese
- meaning_in_context: what the word means in the given sentence; an empty string when there is \
no sentence
- senses: 1 to 4 main meanings, each a few words, not sentences
- examples: up to 2 short example sentences, each with source (in the word's language) and \
translation (in the explanation language)
- notes: one or two sentences on grammar or usage, for example which form the word is in
Write pos, meaning_in_context, senses, translations and notes in the explanation language. \
Keep every field short.";

/// The worked example: (user, assistant) for an explanation in `lang`. The example word is
/// in another language than the explanation, and is an inflected form.
fn explain_example(lang: Lang) -> (String, &'static str) {
    if lang == Lang::Ru {
        let user = explain_user(&ExplainPrompt {
            word: "ran",
            from: Lang::En,
            context: Some("She ran to the station."),
            lang,
            base_form: Some("run"),
            dictionary: &[
                "run (verb)\n1. to move quickly on foot\n2. to manage, to operate".into(),
            ],
        });
        let answer = r#"{"lemma": "run", "pos": "глагол", "pronunciation": "/rʌn/", "meaning_in_context": "бежала: быстро шла пешком к станции", "senses": ["бежать", "управлять, руководить"], "examples": [{"source": "He runs every morning.", "translation": "Он бегает каждое утро."}], "notes": "ran — прошедшее время неправильного глагола run (run, ran, run)."}"#;
        return (user, answer);
    }
    let user = explain_user(&ExplainPrompt {
        word: "бежала",
        from: Lang::Ru,
        context: Some("Она бежала к станции."),
        lang,
        base_form: Some("бежать"),
        dictionary: &["бежать (verb)\n1. to run\n2. to flee, to escape".into()],
    });
    let answer = match lang {
        Lang::Zh => {
            r#"{"lemma": "бежать", "pos": "动词", "pronunciation": "[bʲɪˈʐatʲ]", "meaning_in_context": "（她）当时正跑向车站", "senses": ["跑", "逃跑，逃走"], "examples": [{"source": "Дети бегут в школу.", "translation": "孩子们跑去上学。"}], "notes": "бежала 是 бежать 的过去时阴性单数形式。бежать 是不规则动词：бегу, бежишь, бегут。"}"#
        }
        _ => {
            r#"{"lemma": "бежать", "pos": "verb", "pronunciation": "[bʲɪˈʐatʲ]", "meaning_in_context": "was running: she was hurrying to the station on foot", "senses": ["to run", "to flee, to escape"], "examples": [{"source": "Дети бегут в школу.", "translation": "The children are running to school."}], "notes": "бежала is the past tense, feminine singular. бежать is irregular: бегу, бежишь, бегут."}"#
        }
    };
    (user, answer)
}

fn explain_user(p: &ExplainPrompt<'_>) -> String {
    let mut s = format!("Word: {}\nWord language: {}\n", p.word, lang_name(p.from));
    if let Some(c) = p.context {
        s.push_str(&format!("Sentence: {c}\n"));
    }
    if let Some(b) = p.base_form.filter(|b| *b != p.word) {
        s.push_str(&format!("Base form (from the dictionary): {b}\n"));
    }
    if p.dictionary.is_empty() {
        s.push_str("Dictionary entries: none\n");
    } else {
        s.push_str("Dictionary entries:\n");
        for e in p.dictionary {
            s.push_str(e);
            s.push_str("\n\n");
        }
    }
    s.push_str(&format!("Explanation language: {}", lang_name(p.lang)));
    s
}

/// Messages for a word explanation: instructions, one worked example turn, the request.
pub fn explanation_messages(p: &ExplainPrompt<'_>) -> Vec<ChatMessage> {
    let (ex_user, ex_answer) = explain_example(p.lang);
    vec![
        ChatMessage::system(EXPLAIN_SYSTEM),
        ChatMessage::user(ex_user),
        ChatMessage::assistant(ex_answer),
        ChatMessage::user(explain_user(p)),
    ]
}

#[cfg(test)]
mod tests {
    /// 007 T024: MADLAD's input is the target tag and the text, nothing else (research R1).
    #[test]
    fn lang_tag_input_is_tag_space_text() {
        use crate::lang::Lang;
        assert_eq!(
            super::lang_tag_input("我在读书。", Lang::En),
            "<2en> 我在读书。"
        );
        assert_eq!(super::lang_tag_input("I read.", Lang::Zh), "<2zh> I read.");
        assert_eq!(super::lang_tag_input("I read.", Lang::Ru), "<2ru> I read.");
    }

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

    fn knigami(lang: Lang, context: Option<&str>, dictionary: &[String]) -> String {
        render(&explanation_messages(&ExplainPrompt {
            word: "книгами",
            from: Lang::Ru,
            context,
            lang,
            base_form: (!dictionary.is_empty()).then_some("книга"),
            dictionary,
        }))
    }

    #[test]
    fn explanation_with_context_and_dictionary() {
        let dict = ["книга (noun)\n1. book\n2. register, ledger".to_owned()];
        insta::assert_snapshot!(knigami(Lang::En, Some("Он пришёл с книгами."), &dict));
    }

    #[test]
    fn explanation_without_context_or_dictionary() {
        insta::assert_snapshot!(knigami(Lang::En, None, &[]));
    }

    #[test]
    fn explanation_in_each_language() {
        let dict = ["книга (noun)\n1. book".to_owned()];
        let mut all = String::new();
        for lang in Lang::ALL {
            all.push_str(&format!(
                "=== {lang}\n{}\n\n",
                knigami(lang, Some("С книгами."), &dict)
            ));
        }
        insta::assert_snapshot!(all);
    }

    #[test]
    fn explanation_has_one_example_turn() {
        let msgs = explanation_messages(&ExplainPrompt {
            word: "打算",
            from: Lang::Zh,
            context: None,
            lang: Lang::Ru,
            base_form: Some("打算"),
            dictionary: &[],
        });
        let roles: Vec<_> = msgs.iter().map(|m| m.role.as_str()).collect();
        assert_eq!(roles, ["system", "user", "assistant", "user"]);
        // The example answer is valid JSON in the grammar's key order.
        let answer = &msgs[2].content;
        assert!(crate::llm::explain::parse(answer).is_ok());
        let pos: Vec<usize> = crate::llm::grammar::KEYS
            .iter()
            .map(|k| answer.find(&format!("\"{k}\":")).unwrap())
            .collect();
        assert!(pos.windows(2).all(|w| w[0] < w[1]));
        // A base form equal to the word is not repeated.
        assert!(!msgs[3].content.contains("Base form"));
    }

    #[test]
    fn translation_prompt_keeps_paragraphs_verbatim() {
        let text = "Первый абзац.\n\nВторой абзац.";
        let msgs = translation_messages(text, Lang::Ru, Lang::En);
        insta::assert_snapshot!(render(&msgs));
        assert_eq!(PROMPT_VERSION, 1);
    }
}
