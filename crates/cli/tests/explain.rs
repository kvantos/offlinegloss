//! 002 T047: `explain` with the scripted engine and fixture dictionaries
//! (contracts/cli.md `explain`, spec US2).

mod common;

use std::time::{Duration, Instant};

use common::{Env, finish, read_until};
use offlinegloss_core::test_util::llm::{Script, ScriptedTurn};

const KNIGA: &str = r#"{"lemma": "книгами", "pos": "noun", "pronunciation": "ˈknʲiɡə",
 "meaning_in_context": "with books (instrumental plural)", "senses": ["book", "register, ledger"],
 "examples": [{"source": "Я читаю интересную книгу.", "translation": "I am reading an interesting book."}],
 "notes": "книгами is the instrumental plural."}"#;

fn env(answers: &[&str]) -> Env {
    let e = Env::with_dicts();
    e.model("tiny");
    e.set_script(&Script::turns(
        answers.iter().map(|a| ScriptedTurn::text(&[a])).collect(),
    ));
    e
}

#[test]
fn dictionary_first_then_structured_explanation() {
    let e = env(&[KNIGA]);
    let (code, out, err) = e.run(&[
        "explain",
        "книгами",
        "--context",
        "Он пришёл с книгами.",
        "--lang",
        "en",
    ]);
    assert_eq!(code, 0, "{err}");
    let rule = out.find("── AI explanation (tiny) ──").expect(&out);
    let entry = out.find("книгами → книга").expect(&out);
    assert!(entry < rule, "dictionary before the explanation:\n{out}");
    let ai = &out[rule..];
    assert!(
        ai.contains("книга  (noun)  [ˈknʲiɡə]"),
        "dictionary lemma wins:\n{ai}"
    );
    assert!(ai.contains("In this sentence: with books (instrumental plural)"));
    assert!(ai.contains("Senses:\n  1. book\n  2. register, ledger"));
    assert!(
        ai.contains("Examples:\n  Я читаю интересную книгу. — I am reading an interesting book.")
    );
    assert!(ai.contains("Notes: книгами is the instrumental plural."));
    assert!(!ai.contains("not backed"));
}

#[test]
fn json_shape() {
    let e = env(&[KNIGA]);
    let (code, v) = e.json(&["explain", "книгами", "--context", "Он пришёл с книгами."]);
    assert_eq!(code, 0);
    assert_eq!(v["word"], "книгами");
    assert_eq!(v["context"], "Он пришёл с книгами.");
    assert_eq!(v["lang"], "en");
    assert_eq!(v["from"], "ru");
    assert_eq!(v["model"], "tiny");
    assert_eq!(v["backed_by_dictionary"], true);
    assert_eq!(v["dictionary"][0]["entry"]["headword"], "книга");
    let x = &v["explanation"];
    assert_eq!(x["structured"], true);
    assert_eq!(x["lemma"], "книга");
    assert_eq!(x["senses"][1], "register, ledger");
    assert_eq!(
        x["examples"][0]["translation"],
        "I am reading an interesting book."
    );
}

#[test]
fn unknown_word_is_not_backed() {
    let answer = r#"{"lemma": "zzyzx", "pos": "noun", "pronunciation": "", "meaning_in_context": "",
        "senses": ["a place name"], "examples": [], "notes": ""}"#;
    let e = env(&[answer]);
    let (code, out, _) = e.run(&["explain", "zzyzx"]);
    assert_eq!(code, 0);
    assert!(out.starts_with("Not in installed dictionaries.\n"), "{out}");
    assert!(
        out.trim_end().ends_with("(not backed by a dictionary)"),
        "{out}"
    );
    assert!(
        !out.contains("Examples:") && !out.contains("Notes:"),
        "empty parts hidden: {out}"
    );
    let (_, v) = e.json(&["explain", "zzyzx"]);
    assert_eq!(v["backed_by_dictionary"], false);
    assert_eq!(v["explanation"]["pronunciation"], serde_json::Value::Null);
}

#[test]
fn broken_answers_fall_back_to_unstructured() {
    let e = env(&[
        "{\"lemma\": \"кни",
        "Книгами is the instrumental plural of книга.",
    ]);
    let (code, out, _) = e.run(&["explain", "книгами"]);
    assert_eq!(code, 0);
    assert!(
        out.contains("(unstructured answer)\nКнигами is the instrumental plural of книга."),
        "{out}"
    );
    let e = env(&["nope", "still nope"]);
    let (_, v) = e.json(&["explain", "книгами"]);
    assert_eq!(v["explanation"]["structured"], false);
    assert_eq!(v["explanation"]["text"], "still nope");
}

#[test]
fn explanation_language_from_config_and_option() {
    let e = env(&[KNIGA, KNIGA]);
    e.config("[model]\nactive = \"tiny\"\n[explain]\nlang = \"zh\"\n");
    let (_, v) = e.json(&["explain", "книгами"]);
    assert_eq!(v["lang"], "zh");
    let (_, v) = e.json(&["explain", "книгами", "--lang", "ru"]);
    assert_eq!(v["lang"], "ru");
}

#[test]
fn no_model_prints_entries_then_exits_6() {
    let e = Env::with_dicts();
    let (code, out, err) = e.run(&["explain", "книгами"]);
    assert_eq!(code, 6, "{err}");
    assert!(out.contains("книгами → книга"), "{out}");
    assert!(!out.contains("AI explanation"));
    assert!(
        err.contains("AI explanation needs a language model"),
        "{err}"
    );
    assert!(err.contains("offlinegloss model catalog"), "{err}");
}

#[test]
fn usage_errors_exit_2() {
    let e = env(&[]);
    for args in [
        vec!["explain", "  "],
        vec!["explain", "123"],
        vec!["explain", "книгами", "--lang", "xx"],
    ] {
        let (code, _, err) = e.run(&args);
        assert_eq!(code, 2, "{args:?}: {err}");
        assert!(!err.contains("Loading"));
    }
    let long = "a".repeat(101);
    assert_eq!(e.run(&["explain", &long]).0, 2);
}

#[cfg(unix)]
#[test]
fn ctrl_c_stops_within_a_second() {
    let e = Env::with_dicts();
    e.model("tiny");
    e.set_script(&Script::turns(vec![ScriptedTurn::slow(
        &["{", "\"lemma\"", ": "],
        5000,
    )]));
    let mut child = e.spawn(&["explain", "книгами"]);
    read_until(&mut child, "── AI explanation (tiny) ──");
    std::thread::sleep(Duration::from_millis(100));
    let t = Instant::now();
    common::interrupt(&child);
    let (code, _, err) = finish(child);
    assert!(
        t.elapsed() < Duration::from_secs(1),
        "took {:?}",
        t.elapsed()
    );
    assert_eq!(code, 130, "{err}");
    assert!(err.contains("[cancelled]"));
}
