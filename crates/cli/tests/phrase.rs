//! 009: `phrase` offline (contracts/cli.md), with the fixture thesaurus and the phrase bank.

mod common;

use common::Env;
use offlinegloss_core::test_util::install_phrase_fixtures;
use offlinegloss_core::test_util::llm::{Script, ScriptedTurn};
use serde_json::Value;

const ANSWER: &str = r#"{"results":[{"kind":"phrasing","text":"begin again","meaning":"start once more","register":"neutral","example":"We had to begin again."},{"kind":"idiom","text":"start from scratch","meaning":"begin with nothing","register":"informal","example":"We started from scratch."},{"kind":"idiom","text":"burn the midnight oil","meaning":"work late","register":"informal","example":"We burned the midnight oil."},{"kind":"phrasal_verb","text":"go back over","meaning":"look at it again","register":"neutral","example":"Let's go back over the plan."},{"kind":"saying","text":"Rome was not built in a day.","meaning":"big things take time","register":"neutral","example":"Be patient."}]}"#;

/// Fixtures and a scripted model that always gives [`ANSWER`].
fn env_ai() -> Env {
    let env = env();
    env.model("gen");
    env.set_script(&Script {
        fallback: Some(ScriptedTurn::text(&[ANSWER])),
        ..Script::default()
    });
    env
}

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
    assert_eq!(v["functions"].as_array().unwrap().len(), 24);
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
fn a_switched_off_thesaurus_is_not_called_missing() {
    let env = env();
    let (code, _, err) = env.run(&["dict", "disable", "test-thesaurus-en"]);
    assert_eq!(code, 0, "{err}");
    let (code, _, err) = env.run(&["phrase", "however"]);
    assert_eq!(code, 0, "{err}");
    assert!(
        err.contains("switched off: offlinegloss dict enable test-thesaurus-en"),
        "{err}"
    );
    assert!(!err.contains("dict install"), "{err}");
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

#[test]
fn ai_results_after_the_offline_ones() {
    let env = env_ai();
    let (code, out, err) = env.run(&["phrase", "issue", "--ai"]);
    assert_eq!(code, 0, "{err}");
    let syn = out.find("SYNONYMS").unwrap();
    let ai = out.find("PHRASINGS (AI)").unwrap();
    assert!(syn < ai, "{out}");
    assert!(
        out.contains("IDIOMS (AI)") && out.contains("PHRASAL VERBS (AI)"),
        "{out}"
    );
    assert!(out.contains("(not confirmed)"), "{out}");
    // Invented saying dropped, confirmed idiom unmarked.
    assert!(!out.contains("Rome"), "{out}");
    let line = out
        .lines()
        .find(|l| l.contains("start from scratch"))
        .unwrap();
    assert!(!line.contains("not confirmed"));
    assert!(err.contains("Asking gen"), "{err}");
    assert!(err.contains("AI results can be wrong"), "{err}");
}

#[test]
fn ai_snapshot() {
    let env = env_ai();
    let (code, out, err) = env.run(&["phrase", "start again from the beginning", "--ai"]);
    assert_eq!(code, 0, "{err}");
    insta::assert_snapshot!(out);
}

#[test]
fn model_kinds_imply_ai_and_register_filters() {
    let env = env_ai();
    let (code, out, err) = env.run(&["phrase", "start again", "--kind", "idiom"]);
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains("IDIOMS (AI)") && !out.contains("PHRASINGS"),
        "{out}"
    );
    let (code, out, _) = env.run(&["phrase", "start again", "--ai", "--register", "formal"]);
    assert_eq!(code, 0);
    assert!(!out.contains("informal"), "{out}");
}

#[test]
fn ai_json_has_the_model_run() {
    let env = env_ai();
    let (code, out, _) = env.run(&["--json", "phrase", "start again", "--ai"]);
    assert_eq!(code, 0);
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["model"]["id"], "gen");
    let kinds: Vec<&str> = v["groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["phrasing", "idiom", "phrasal_verb"]);
}

#[test]
fn without_a_model_the_offline_results_stay() {
    let env = env();
    let (code, out, err) = env.run(&["phrase", "issue", "--ai"]);
    assert_ne!(code, 0);
    assert!(out.contains("SYNONYMS"), "{out}");
    assert!(
        err.contains("Phrase search with the model needs a language model"),
        "{err}"
    );
    let (_, out, _) = env.run(&["--json", "phrase", "issue", "--ai"]);
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["model"]["error"]["code"], "model_needed");
    assert!(!v["groups"].as_array().unwrap().is_empty());
}

#[test]
fn an_unreadable_answer_keeps_the_offline_results() {
    let env = env();
    env.model("gen");
    env.set_script(&Script {
        fallback: Some(ScriptedTurn::text(&["not json"])),
        ..Script::default()
    });
    let (code, out, err) = env.run(&["phrase", "issue", "--ai"]);
    assert_ne!(code, 0);
    assert!(out.contains("SYNONYMS"), "{out}");
    assert!(err.contains("could not be read"), "{err}");
}

#[cfg(target_os = "linux")]
#[test]
fn on_a_terminal_nothing_found_asks_for_the_model() {
    let env = env_ai();
    let (code, out) = env.run_tty(&["phrase", "start again from the beginning"], "y\n");
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("Ask the model?"), "{out}");
    assert!(out.contains("IDIOMS (AI)"), "{out}");
    let (code, out) = env.run_tty(&["phrase", "start again from the beginning"], "n\n");
    assert_eq!(code, 0, "{out}");
    assert!(!out.contains("IDIOMS (AI)"), "{out}");
}

const REPLACE_ANSWER: &str = r#"{"results":[{"text":"deal with","register":"neutral","sentence":"We need to deal with the billing problem."},{"text":"tackle","register":"neutral","sentence":"We need to tackle the billing problem."},{"text":"resolve","register":"formal","sentence":"We need to resolve the billing problem."},{"text":"fix","register":"neutral","sentence":"We must fix the billing problem."}]}"#;

fn env_replace() -> Env {
    let env = env();
    env.model("gen");
    env.set_script(&Script {
        fallback: Some(ScriptedTurn::text(&[REPLACE_ANSWER])),
        ..Script::default()
    });
    env
}

#[test]
fn in_a_sentence_without_the_model() {
    let env = env();
    let (code, out, err) = env.run(&["phrase", "issue", "--in", "We will issue a statement."]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains(" verb ") && !out.contains(" noun "), "{out}");
    assert!(err.contains("Fit to the sentence was not checked"), "{err}");
}

#[test]
fn in_a_sentence_with_the_model() {
    let env = env_replace();
    let (code, out, err) = env.run(&[
        "phrase",
        "address",
        "--in",
        "We need to address the billing problem.",
        "--ai",
    ]);
    assert_eq!(code, 0, "{err}");
    insta::assert_snapshot!(out);
    assert!(!out.contains("fix"), "{out}");
    assert!(err.contains("change nothing else"), "{err}");
    assert!(!err.contains("not confirmed"), "{err}");

    let (code, out, _) = env.run(&[
        "--json",
        "phrase",
        "address",
        "--in",
        "We need to address the billing problem.",
        "--ai",
    ]);
    assert_eq!(code, 0);
    let v: Value = serde_json::from_str(&out).unwrap();
    let g = v["groups"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["kind"] == "phrasing")
        .unwrap();
    assert_eq!(g["results"].as_array().unwrap().len(), 3, "{out}");
    assert_eq!(
        g["results"][0]["sentence"],
        "We need to deal with the billing problem."
    );
}

#[test]
fn in_a_sentence_without_the_word() {
    let env = env_replace();
    let (code, _, err) = env.run(&["phrase", "address", "--in", "We fix it.", "--ai"]);
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("not in the sentence"), "{err}");
    let (code, _, err) = env.run(&[
        "phrase",
        "address",
        "--in",
        "We address it.",
        "--kind",
        "idiom",
    ]);
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("replacements"), "{err}");
}

/// T056: queries, sentences and the model's results stay out of the data directory and the
/// history (SC-007, R8).
#[test]
fn nothing_is_stored() {
    let env = env();
    env.model("gen");
    let result = r#"{"results":[{"kind":"phrasing","text":"zorblequartz again","meaning":"zorblemeaning","register":"neutral","example":"We did zorblequartz again."}]}"#;
    env.set_script(&Script {
        fallback: Some(ScriptedTurn::text(&[result])),
        ..Script::default()
    });
    let marks = [
        "xylophonequartz",
        "zorblequartz",
        "zorblemeaning",
        "quokkasentence",
    ];
    let sentence = "We discussed the issue with quokkasentence.";
    for args in [
        vec!["phrase", "start xylophonequartz over"],
        vec!["phrase", "start xylophonequartz over", "--ai"],
        vec!["--json", "phrase", "start xylophonequartz over", "--ai"],
        vec!["phrase", "issue", "--in", sentence],
        vec!["phrase", "issue", "--in", sentence, "--ai"],
    ] {
        env.run(&args);
    }
    let (_, out, _) = env.run(&["phrase", "start xylophonequartz over", "--ai"]);
    assert!(out.contains("zorblequartz"), "{out}");

    fn files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                files(&p, out)
            } else {
                out.push(p)
            }
        }
    }
    let mut all = Vec::new();
    files(env.t.dir.path(), &mut all);
    assert!(all.iter().any(|p| p.ends_with("user.db")), "{all:?}");
    // The scripted model's answers are the test's own file, beside the data directory.
    for p in all.iter().filter(|p| !p.ends_with("script.json")) {
        let data = std::fs::read(p).unwrap();
        for m in marks {
            let found = data.windows(m.len()).any(|w| w == m.as_bytes());
            assert!(!found, "{m} in {}", p.display());
        }
    }
    let (_, out, _) = env.run(&["--json", "history", "list"]);
    for m in marks {
        assert!(!out.contains(m), "{out}");
    }
}
