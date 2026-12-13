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
