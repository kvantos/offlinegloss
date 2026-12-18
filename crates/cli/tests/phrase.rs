//! 009: `phrase` offline (contracts/cli.md), with the fixture thesaurus and the phrase bank.

mod common;

use common::Env;
use offlinegloss_core::test_util::install_phrase_fixtures;
use serde_json::Value;

fn env() -> Env {
    let env = Env::new();
    install_phrase_fixtures(&env.t.paths).unwrap();
    env
}

#[test]
fn synonyms_by_sense_with_base_form() {
    let env = env();
    let (code, out, err) = env.run(&["phrase", "issues"]);
    assert_eq!(code, 0, "{err}");
    insta::assert_snapshot!(out);
    assert!(err.contains("Showing results for \"issue\"."), "{err}");
    assert!(err.contains("--all"), "{err}");
    assert!(err.contains("add --ai"), "{err}");
}

#[test]
fn marks_and_all() {
    let env = env();
    let (_, out, _) = env.run(&["phrase", "idiot"]);
    assert!(
        out.contains("dimwit (informal)") && out.contains("fool"),
        "{out}"
    );
    assert!(
        !out.contains("dolt") && !out.contains("nincompoop"),
        "{out}"
    );
    let (_, out, _) = env.run(&["phrase", "idiot", "--all"]);
    assert!(
        out.contains("dolt (offensive)") && out.contains("nincompoop (dated)"),
        "{out}"
    );
}

#[test]
fn phrase_bank_request() {
    let env = env();
    let (code, out, err) = env.run(&["phrase", "request"]);
    assert_eq!(code, 0, "{err}");
    insta::assert_snapshot!(out);
}

#[test]
fn json_is_the_http_shape() {
    let env = env();
    let (code, out, _) = env.run(&["--json", "phrase", "issue", "--kind", "synonym"]);
    assert_eq!(code, 0);
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["query"], "issue");
    let g = &v["groups"][0];
    assert_eq!(g["kind"], "synonym");
    assert_eq!(g["results"][0]["source"], "thesaurus");
    assert!(
        v["groups"]
            .as_array()
            .unwrap()
            .iter()
            .all(|g| g["kind"] == "synonym")
    );
}

#[test]
fn functions_list() {
    let env = Env::new();
    let (code, out, _) = env.run(&["phrase", "--functions"]);
    assert_eq!(code, 0);
    assert!(
        out.contains("request") && out.contains("disagreeing"),
        "{out}"
    );
    let (_, out, _) = env.run(&["--json", "phrase", "--functions"]);
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["functions"].as_array().unwrap().len(), 16);
}

#[test]
fn without_thesaurus_the_bank_still_works() {
    let env = Env::new();
    let (code, out, err) = env.run(&["phrase", "however"]);
    assert_eq!(code, 0, "{err}");
    assert!(err.contains("offlinegloss dict install oewn-en"), "{err}");
    assert!(out.contains("PHRASE BANK · contrast"), "{out}");
}

#[test]
fn nothing_found_hints_at_ai() {
    let env = env();
    let (code, out, err) = env.run(&["phrase", "start again from the beginning"]);
    assert_eq!(code, 0);
    assert!(out.is_empty(), "{out}");
    assert!(err.contains("add --ai"), "{err}");
}

#[test]
fn usage_errors() {
    let env = env();
    let long = "a".repeat(201);
    for (args, needle) in [
        (vec!["phrase", ""], "empty"),
        (vec!["phrase", long.as_str()], "write check"),
        (vec!["phrase", "проблема"], "English"),
        (
            vec!["phrase", "address", "--in", "We fix it."],
            "not in the sentence",
        ),
        (vec!["phrase", "issue", "--model", "x"], "--ai"),
        (vec!["phrase", "issue", "--server", "http://h:1"], "--ai"),
        (vec!["phrase", "issue", "--register", "polite"], "formal"),
        (vec!["phrase", "issue", "--kind", "word"], "phrasal-verb"),
    ] {
        let (code, _, err) = env.run(&args);
        assert_eq!(code, 2, "{args:?}: {err}");
        assert!(err.contains(needle), "{args:?}: {err}");
    }
}

#[test]
fn no_history() {
    let env = env();
    env.run(&["phrase", "issue"]);
    let (_, out, _) = env.run(&["--json", "history", "list"]);
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["items"].as_array().map_or(0, Vec::len), 0, "{out}");
}

#[test]
fn thesaurus_is_marked_in_dict_list() {
    let env = env();
    let (_, out, _) = env.run(&["dict", "list"]);
    // The fixture's name does not say "thesaurus", so the kind is added.
    assert!(out.contains("(thesaurus)"), "{out}");
}

#[test]
fn bank_and_synonyms_together_and_the_chosen_function() {
    let env = env();
    let (_, out, _) = env.run(&["phrase", "however"]);
    assert!(
        out.contains("SYNONYMS") && out.contains("PHRASE BANK · contrast"),
        "{out}"
    );
    let (_, out, _) = env.run(&["phrase", "thanks"]);
    assert!(out.starts_with("PHRASE BANK · appreciation —"), "{out}");
    let (_, out, _) = env.run(&["phrase", "request"]);
    assert!(out.lines().nth(1).unwrap().starts_with(" 1 "), "{out}");
}
