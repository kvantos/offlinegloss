//! 008 US3: wordings for one place (research R7). Recorded answers of real models and
//! hand-written bad ones; no model and no network.

use offlinegloss_core::cancel::CancelFlag;
use offlinegloss_core::llm::{LlmError, PromptFormat};
use offlinegloss_core::test_util::llm::{Script, ScriptedEngine, ScriptedTurn};
use offlinegloss_core::write::Audience;
use offlinegloss_core::write::eval::eval_set;
use offlinegloss_core::write::wording::{Wordings, place, usable, wordings};
use serde_json::{Value, json};

/// The answers `W:0`…`W:7` of a model; the cases of the set start with the same sentences.
fn recorded(model: &str) -> Vec<(usize, String)> {
    let path = format!(
        "{}/tests/fixtures/write/answers-{model}.jsonl",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read_to_string(path)
        .unwrap()
        .lines()
        .filter_map(|l| {
            let v: Value = serde_json::from_str(l).unwrap();
            let n = v["id"].as_str()?.strip_prefix("W:")?.parse().ok()?;
            Some((n, v["text"].as_str()?.to_owned()))
        })
        .collect()
}

#[test]
fn recorded_answers_are_usable() {
    let cases = eval_set().wordings;
    assert_eq!(cases.len(), 30);
    for model in ["gemma-4-e2b", "qwen3.5-4b"] {
        let answers = recorded(model);
        assert_eq!(answers.len(), 8, "{model}");
        for (n, raw) in answers {
            let s = &cases[n].sentence;
            let found = usable(s, s, &raw).expect("readable");
            assert!(!found.is_empty() && found.len() <= 3, "{model} {n}: {raw}");
        }
    }
}

fn kept(text: &str, sentence: &str, answers: &[&str]) -> Vec<String> {
    usable(text, sentence, &json!({ "wordings": answers }).to_string()).unwrap()
}

#[test]
fn no_new_facts() {
    let text = "Hi Anna,\n\nCould you please review the contract? Ben wrote it in May.\n\nTom";
    let s = "Could you please review the contract?";
    let ok = |a: &str| !kept(text, s, &[a]).is_empty();
    assert!(ok("Please review the contract by [day, time]."));
    assert!(ok("Please review the contract by [Friday, 12 May]."));
    assert!(ok("Anna, could you review the contract that Ben wrote?"));
    assert!(ok("May I ask you to review the contract?"));
    assert!(ok("I need your review. Don't you think so?"));
    for bad in [
        "Please review the contract by 5 pm.",
        "Please review the contract by Friday.",
        "Please review the contract today.",
        "Please review the contract by the end of the week.",
        "Please review the contract that Ben wrote in May.",
        "Please review the contract with Carla.",
        "Could you please review the 2nd contract?",
    ] {
        assert!(!ok(bad), "{bad}");
    }
    // What the sentence says itself may stay.
    let s = "We discussed on Friday, 15 May, that Ben pays 1,250 euros today.";
    assert_eq!(
        kept(
            s,
            s,
            &["Ben pays 1,250 euros today, as discussed on 15 May."]
        )
        .len(),
        1
    );
}

#[test]
fn only_finished_and_different_wordings() {
    let s = "The file was sent by Ben.";
    assert!(
        kept(
            s,
            s,
            &[
                "the file was sent by Ben",
                "The file was sent",
                ": ",
                "Ben sent [a."
            ]
        )
        .is_empty()
    );
    assert_eq!(
        kept(
            s,
            s,
            &[
                "Ben sent the file.",
                "Ben sent  the file!",
                "“Ben sent it.”"
            ]
        ),
        ["Ben sent the file.", "“Ben sent it.”"]
    );
    assert_eq!(
        kept(
            s,
            s,
            &[
                "Ben sent it.",
                "It came from Ben.",
                "Ben sent a file.",
                "Ben did it."
            ]
        )
        .len(),
        3
    );
    // A heading or list item has no end mark.
    assert_eq!(
        kept("new server", "new server", &["Order a new server"]).len(),
        1
    );
    for unreadable in ["", "no", "[]", r#"{"wordings":"x"}"#, r#"{"wordings":[1]}"#] {
        assert_eq!(usable(s, s, unreadable), None, "{unreadable}");
    }
}

#[test]
fn a_place_is_widened_to_its_sentences() {
    let text =
        "Hi Anna,\n\nÄpfel are good. We utilize the tool. It works.\n\nWe left.\n\nBye,\nTom";
    let at = |words: &str| {
        let b = text.find(words).unwrap();
        let start = text[..b].chars().count();
        (start, start + words.chars().count())
    };
    let quote = |words: &str| {
        let (a, b) = at(words);
        let p = place(text, a, b).unwrap();
        let chars: Vec<char> = text.chars().collect();
        assert_eq!(chars[p.start..p.end].iter().collect::<String>(), p.quote);
        p.quote
    };
    assert_eq!(quote("utilize"), "We utilize the tool.");
    assert_eq!(quote("We utilize the tool."), "We utilize the tool.");
    assert_eq!(quote("tool. It"), "We utilize the tool. It works.");
    assert_eq!(quote("Hi Anna"), "Hi Anna");

    let end = text.chars().count();
    for (a, b) in [
        (3, 3),
        (5, 4),
        (0, end + 1),
        (at("It works").0, at("We left").1),
    ] {
        assert!(place(text, a, b).is_err(), "{a}..{b}");
    }
    let long = format!("We go {} home.", "very far ".repeat(120));
    assert!(place(&long, 0, 5).unwrap_err().to_string().contains("1000"));
}

fn ask(e: &ScriptedEngine, text: &str, problem: Option<&str>) -> Result<Wordings, LlmError> {
    let p = place(text, 0, 2).unwrap();
    wordings(
        e,
        text,
        &p,
        problem,
        false,
        Audience::Manager,
        &CancelFlag::new(),
    )
}

fn script(turns: &[&str]) -> ScriptedEngine {
    ScriptedEngine::new(Script::turns(
        turns.iter().map(|t| ScriptedTurn::text(&[t])).collect(),
    ))
}

#[test]
fn one_request_with_the_sentence_only() {
    let text = "We utilize it. The secret part stays away.";
    let e = script(&[r#"{"wordings":["We use it."]}"#]);
    let w = ask(&e, text, Some("Long word.")).unwrap();
    assert_eq!(w.suggestions, ["We use it."]);
    let r = e.requests();
    assert_eq!(r.len(), 1);
    let last = &r[0].messages().last().unwrap().content;
    assert!(
        last.contains("Problem: Long word.") && last.contains("manager"),
        "{last}"
    );
    assert!(last.ends_with("Sentence: We utilize it."), "{last}");

    // Nothing better is an answer; unreadable answers get a second try.
    let e = script(&[r#"{"wordings":["We utilize it."]}"#]);
    assert!(ask(&e, text, None).unwrap().suggestions.is_empty());
    let e = script(&["junk", r#"{"wordings":["We use it."]}"#]);
    assert_eq!(ask(&e, text, None).unwrap().answers.len(), 2);
    let e = script(&["junk", "junk"]);
    assert!(ask(&e, text, None).unwrap().suggestions.is_empty());
}

#[test]
fn translation_models_and_cancelling() {
    let e = script(&[]).with_prompt_format(PromptFormat::LangTag);
    assert!(matches!(
        ask(&e, "We utilize it.", None),
        Err(LlmError::ModelNeeded(_))
    ));
    let cancel = CancelFlag::new();
    cancel.cancel();
    let e = script(&["x"]);
    let p = place("We utilize it.", 0, 2).unwrap();
    let r = wordings(
        &e,
        "We utilize it.",
        &p,
        None,
        false,
        Audience::General,
        &cancel,
    );
    assert!(matches!(r, Err(LlmError::Cancelled)));
    assert!(e.requests().is_empty());
}

/// "Soon" is not better as "shortly": only a gap for the fact helps.
#[test]
fn vague_words_need_a_placeholder() {
    let answer = r#"{"wordings":["I will send it shortly.","I will send it by [date]."]}"#;
    let text = "I will send it soon.";
    let p = place(text, 15, 19).unwrap();
    let ask = |needs_fact| {
        let (e, never) = (script(&[answer]), CancelFlag::new());
        let w = wordings(&e, text, &p, None, needs_fact, Audience::General, &never);
        w.unwrap().suggestions
    };
    assert_eq!(ask(true), ["I will send it by [date]."]);
    assert_eq!(ask(false).len(), 2);
}

/// 010 (FR-019; R10 as corrected): wordings in a long text send only the sentence, so their
/// request is as small as in a short text; texts up to 30,000 characters are accepted.
#[test]
fn wordings_in_a_long_text() {
    let mut text = String::from("We utilize it.\n\n");
    while text.chars().count() < 29_000 {
        text.push_str("The team met and talked about the plan for the next weeks.\n\n");
    }
    let e = script(&[r#"{"wordings":["We use it."]}"#]);
    let w = ask(&e, &text, None).unwrap();
    assert_eq!(w.suggestions, ["We use it."]);
    let sent: usize = e.requests()[0]
        .messages()
        .iter()
        .map(|m| m.content.len())
        .sum();
    assert!(sent < 3_000, "{sent}");
    text.push_str(&"More words here. ".repeat(100));
    let err = place(&text, 0, 2).unwrap_err().to_string();
    assert!(err.contains("30000"), "{err}");
}
