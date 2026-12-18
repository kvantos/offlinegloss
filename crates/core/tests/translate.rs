//! 002 T026: translation service with the scripted engine (data-model.md §5
//! TranslateRequest.text, TranslateRequest.from, TranslateRequest.to, Translation.parts,
//! Translation.cancelled; research R11, R12).

use offlinegloss_core::cancel::CancelFlag;
use offlinegloss_core::lang::Lang;
use offlinegloss_core::llm::translate::TranslateRequest;
use offlinegloss_core::llm::{LlmError, Role, service};
use offlinegloss_core::test_util::llm::{Script, ScriptedEngine, ScriptedTurn};

fn req(text: &str, from: Option<Lang>, to: Lang) -> TranslateRequest {
    TranslateRequest {
        text: text.into(),
        from,
        to,
    }
}

fn run(e: &ScriptedEngine, r: &TranslateRequest, max: usize) -> (Result<String, LlmError>, String) {
    let mut streamed = String::new();
    let out = service::translate(e, r, max, &CancelFlag::new(), &mut |t| streamed.push_str(t));
    (out.map(|t| t.text), streamed)
}

#[test]
fn detects_source_and_streams_only_the_translation() {
    let e = ScriptedEngine::new(Script::turns(vec![ScriptedTurn::text(&[
        "<think>\n\n</think>\n\n",
        "我在",
        "图书馆读书。",
        "\n",
    ])]));
    let r = req("Я читаю книгу в библиотеке.", None, Lang::Zh);
    let t = service::translate(&e, &r, 1000, &CancelFlag::new(), &mut |_| {}).unwrap();
    assert_eq!(t.text, "我在图书馆读书。");
    assert_eq!(
        (t.from, t.to, t.detected, t.parts, t.cancelled),
        (Lang::Ru, Lang::Zh, true, 1, false)
    );
    assert_eq!(t.model_id, "scripted");

    let sent = &e.requests()[0];
    assert_eq!(sent.messages()[0].role, Role::System);
    assert!(
        sent.messages()[0]
            .content
            .contains("from Russian to Simplified Chinese")
    );
    assert_eq!(sent.messages()[1].content, "Я читаю книгу в библиотеке.");
    assert_eq!(sent.temperature, 0.2);
    assert_eq!(sent.top_p, 0.9);
    // 2 × input tokens (estimate) + 64
    assert_eq!(
        sent.max_tokens,
        2 * offlinegloss_core::llm::estimate_tokens(&r.text) as u32 + 64
    );
}

#[test]
fn given_source_overrides_detection() {
    let e = ScriptedEngine::new(Script::default());
    let r = req("Mixed 书 text", Some(Lang::Zh), Lang::En);
    let t = service::translate(&e, &r, 1000, &CancelFlag::new(), &mut |_| {}).unwrap();
    assert_eq!((t.from, t.detected), (Lang::Zh, false));
}

#[test]
fn usage_errors_never_reach_the_engine() {
    let e = ScriptedEngine::new(Script::default());
    for r in [
        req("   \n", None, Lang::En),
        req(&"a".repeat(10_001), None, Lang::Ru),
        req("Hello", None, Lang::En),
        req("123", None, Lang::En),
    ] {
        let err = run(&e, &r, 1000).0.unwrap_err();
        assert_eq!(err.code(), "usage", "{r:?}");
    }
    assert!(e.requests().is_empty());
}

#[test]
fn long_text_is_translated_in_parts_and_joined_with_original_breaks() {
    let e = ScriptedEngine::new(Script::turns(vec![
        ScriptedTurn::text(&["First paragraph.\n\n"]),
        ScriptedTurn::text(&["Second paragraph."]),
    ]));
    let text = "Первый абзац, довольно длинный.\n\n\nВторой абзац.";
    // Each paragraph alone fits, both together do not.
    let (out, streamed) = run(&e, &req(text, None, Lang::En), 10);
    assert_eq!(out.unwrap(), "First paragraph.\n\n\nSecond paragraph.");
    assert_eq!(streamed, "First paragraph.\n\n\nSecond paragraph.");
    let sent = e.requests();
    assert_eq!(sent.len(), 2);
    assert_eq!(
        sent[0].messages()[1].content,
        "Первый абзац, довольно длинный."
    );
    assert_eq!(sent[1].messages()[1].content, "Второй абзац.");
}

#[test]
fn several_short_paragraphs_go_in_one_request() {
    let e = ScriptedEngine::new(Script::turns(vec![ScriptedTurn::text(&["A.\n\nB."])]));
    let (out, _) = run(&e, &req("А.\n\nБ.", None, Lang::En), 1000);
    assert_eq!(out.unwrap(), "A.\n\nB.");
    assert_eq!(e.requests()[0].messages()[1].content, "А.\n\nБ.");
}

#[test]
fn cancel_mid_stream_returns_partial_text() {
    let e = ScriptedEngine::new(Script::turns(vec![
        ScriptedTurn::slow(&["One ", "two ", "three ", "four"], 20),
        ScriptedTurn::text(&["never"]),
    ]));
    let cancel = CancelFlag::new();
    let c2 = cancel.clone();
    let mut n = 0;
    let t = service::translate(
        &e,
        &req("Раз два три четыре.\n\nПять.", None, Lang::En),
        5,
        &cancel,
        &mut |_| {
            n += 1;
            if n == 2 {
                c2.cancel();
            }
        },
    )
    .unwrap();
    assert!(t.cancelled);
    assert_eq!(t.text, "One two");
    assert_eq!(e.requests().len(), 1, "the second part is not started");
}

// ------------------------------------------------------------------ 007 US2 (T025, T026, T029)

mod seq2seq {
    use super::*;
    use offlinegloss_core::llm::translate::{self, EntityFilter, SEQ2SEQ_PIECE_TOKENS};
    use offlinegloss_core::llm::{GenInput, PromptFormat};
    use offlinegloss_core::test_util::llm::ScriptedRule;

    /// One token per whitespace-separated word, CJK characters one each.
    fn words(s: &str) -> usize {
        offlinegloss_core::llm::estimate_tokens(s)
    }

    fn texts(parts: &[translate::Part]) -> Vec<&str> {
        parts.iter().map(|p| p.text.as_str()).collect()
    }

    #[test]
    fn splits_at_sentence_ends_keeping_punctuation() {
        let parts = translate::split_sentences("我读书。你呢？Hi! Ok.", 1, &|_| 1);
        assert_eq!(texts(&parts), ["我读书。", "你呢？", "Hi!", "Ok."]);
        assert_eq!(parts[2].sep_after, " ");
        assert_eq!(parts[3].sep_after, "");
    }

    #[test]
    fn one_sentence_per_piece_and_paragraph_breaks_kept() {
        // MADLAD drops the second of two packed Chinese sentences (007 T044), so sentences
        // are never packed.
        let text = "One two. Three four. Five six.\n\nSeven eight.";
        let parts = translate::split_sentences(text, 200, &|s: &str| s.split_whitespace().count());
        assert_eq!(
            texts(&parts),
            ["One two.", "Three four.", "Five six.", "Seven eight."]
        );
        assert_eq!(parts[0].sep_after, " ");
        assert_eq!(parts[2].sep_after, "\n\n", "paragraph break kept");
        let joined: String = parts
            .iter()
            .map(|p| format!("{}{}", p.text, p.sep_after))
            .collect();
        assert_eq!(joined, text);
    }

    #[test]
    fn never_two_paragraphs_in_one_piece() {
        let parts = translate::split_sentences("A.\n\nB.", 200, &words);
        assert_eq!(texts(&parts), ["A.", "B."]);
    }

    #[test]
    fn a_sentence_over_the_limit_is_cut_at_the_limit() {
        let long = vec!["word"; 30].join(" ");
        let count = |s: &str| s.split_whitespace().count();
        let parts = translate::split_sentences(&long, 8, &count);
        assert!(parts.len() >= 4, "{parts:?}");
        assert!(parts.iter().all(|p| count(&p.text) <= 8), "{parts:?}");
        let joined: String = parts
            .iter()
            .map(|p| format!("{}{}", p.text, p.sep_after))
            .collect();
        assert_eq!(joined, long);
        assert_eq!(SEQ2SEQ_PIECE_TOKENS, 200);
    }

    #[test]
    fn entities_are_decoded_and_nothing_else_changes() {
        assert_eq!(
            translate::decode_entities("a &lt;b&gt; &amp; &quot;c&quot; &#39;d&#39; &nbsp; ,?"),
            "a <b> & \"c\" 'd' &nbsp; ,?"
        );
        // Streaming: an entity split across chunks.
        let mut f = EntityFilter::default();
        let mut out = f.push("x &l");
        out += &f.push("t;y &");
        out += &f.push("amp");
        out += &f.push("; z &");
        out += &f.finish();
        assert_eq!(out, "x <y & z &");
    }

    fn lang_tag_engine(rules: Vec<ScriptedRule>) -> ScriptedEngine {
        ScriptedEngine::with_info(
            Script {
                rules,
                ..Script::default()
            },
            "madlad",
            1024,
        )
        .with_prompt_format(PromptFormat::LangTag)
    }

    fn rule(contains: &str, chunks: &[&str]) -> ScriptedRule {
        ScriptedRule {
            contains: contains.into(),
            seq2seq: true,
            turn: ScriptedTurn::text(chunks),
        }
    }

    #[test]
    fn lang_tag_model_gets_seq2seq_pieces_in_order() {
        let e = lang_tag_engine(vec![
            rule("Я читаю.", &[" I", " read&#39;s."]),
            rule("Ты?", &[" You &", "amp; me?"]),
            rule("Новый абзац.", &[" New", " paragraph."]),
        ]);
        let r = req("Я читаю. Ты?\n\nНовый абзац.", None, Lang::En);
        let mut streamed = String::new();
        let t = service::translate(&e, &r, 1000, &CancelFlag::new(), &mut |s| {
            streamed.push_str(s)
        })
        .unwrap();
        assert_eq!(t.text, "I read's. You & me?\n\nNew paragraph.");
        assert_eq!(streamed, t.text);
        assert_eq!(t.parts, 3);
        assert_eq!(t.model_id, "madlad");
        let sent: Vec<String> = e
            .requests()
            .iter()
            .map(|r| match &r.input {
                GenInput::Seq2Seq(s) => s.clone(),
                GenInput::Chat(_) => panic!("chat request to a lang_tag model"),
            })
            .collect();
        assert_eq!(sent, ["<2en> Я читаю.", "<2en> Ты?", "<2en> Новый абзац."]);
        assert!(e.requests().iter().all(|r| r.temperature == 0.0));
    }

    #[test]
    fn sentences_are_joined_with_the_target_spacing() {
        let e = lang_tag_engine(vec![
            rule("<2en> 我读书。", &[" I read."]),
            rule("<2en> 你呢？", &[" And you?"]),
            rule("<2zh> I read.", &[" 我读书。"]),
            rule("<2zh> And you?", &[" 你呢？"]),
        ]);
        let run = |text: &str, to| {
            service::translate(
                &e,
                &req(text, None, to),
                1000,
                &CancelFlag::new(),
                &mut |_| {},
            )
            .unwrap()
            .text
        };
        assert_eq!(run("我读书。你呢？", Lang::En), "I read. And you?");
        assert_eq!(run("I read. And you?", Lang::Zh), "我读书。你呢？");
        assert_eq!(run("我读书。\n\n你呢？", Lang::En), "I read.\n\nAnd you?");
    }

    #[test]
    fn lang_tag_translation_cancels_within_a_piece() {
        let e = ScriptedEngine::with_info(
            Script {
                rules: vec![ScriptedRule {
                    contains: "Раз.".into(),
                    seq2seq: true,
                    turn: ScriptedTurn::slow(&[" One", " two", " three", " four"], 50),
                }],
                ..Script::default()
            },
            "madlad",
            1024,
        )
        .with_prompt_format(PromptFormat::LangTag);
        let cancel = CancelFlag::new();
        let c = cancel.clone();
        let mut n = 0;
        let t = service::translate(
            &e,
            &req("Раз. Два.", Some(Lang::Ru), Lang::En),
            1000,
            &cancel,
            &mut |_| {
                n += 1;
                if n == 2 {
                    c.cancel();
                }
            },
        )
        .unwrap();
        assert!(t.cancelled);
        assert_eq!(e.requests().len(), 1, "second piece never sent");
        assert!(t.text.starts_with("One two"), "{}", t.text);
    }
}

/// 010 research R7 (T052): a translation the context cut is an error, not a shorter text.
#[test]
fn a_cut_translation_is_an_error() {
    let e = ScriptedEngine::new(Script::turns(vec![ScriptedTurn::cut(&["我在"])]));
    let (out, streamed) = run(&e, &req("Я читаю книгу.", Some(Lang::Ru), Lang::Zh), 1000);
    assert!(matches!(out, Err(LlmError::AnswerCut)), "{out:?}");
    assert_eq!(streamed, "我在");
    assert!(
        LlmError::AnswerCut.to_string().contains("cut"),
        "{}",
        LlmError::AnswerCut
    );
}
