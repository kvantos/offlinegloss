//! 002 T065: `eval` with the scripted engine (contracts/cli.md `eval`).

mod common;

use std::time::Duration;

use common::{Env, finish};
use offlinegloss_core::test_util::llm::{Script, ScriptedRule, ScriptedTurn, eval_script};

fn env() -> Env {
    let e = Env::with_dicts();
    e.model("tiny");
    e.set_script(&eval_script());
    e
}

fn reports(dir: &std::path::Path) -> (String, String) {
    let mut md = None;
    let mut jsonl = None;
    for f in std::fs::read_dir(dir).unwrap().flatten() {
        let p = f.path();
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.contains("-tiny."), "{name}");
        match p.extension().unwrap().to_str().unwrap() {
            "md" => md = Some(std::fs::read_to_string(&p).unwrap()),
            "jsonl" => jsonl = Some(std::fs::read_to_string(&p).unwrap()),
            "json" => assert!(name.ends_with(".summary.json"), "{name}"),
            other => panic!("unexpected file .{other}"),
        }
    }
    (md.expect("md report"), jsonl.expect("jsonl"))
}

#[test]
fn limit_writes_both_reports_and_prints_the_summary() {
    let e = env();
    let out = e.t.dir.path().join("reports");
    let (code, stdout, err) = e.run(&["eval", "--limit", "2", "--out", out.to_str().unwrap()]);
    assert_eq!(code, 0, "{err}");
    assert!(stdout.starts_with("| Direction | Items |"), "{stdout}");
    assert!(stdout.contains("| ru | 2 | 2/2 (100%) |"), "{stdout}");
    assert!(
        err.contains("[1/18] s-zh-01>en") && err.contains("[18/18] w-ru-02"),
        "{err}"
    );
    assert!(err.contains("Report: "));
    let (md, jsonl) = reports(&out);
    assert!(md.contains("| Model | tiny — Test model tiny |"), "{md}");
    assert!(md.contains("partial: first 2"));
    assert_eq!(jsonl.lines().count(), 18);
}

#[test]
fn default_dir_and_only() {
    let e = env();
    let (code, v) = e.json(&["eval", "--only", "explain", "--limit", "1"]);
    assert_eq!(code, 0, "{v}");
    assert_eq!(v["done"], 3);
    assert_eq!(v["incomplete"], false);
    assert!(
        v["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["kind"] == "explain")
    );
    let dir = e.t.paths.eval_dir();
    assert!(
        v["report"]
            .as_str()
            .unwrap()
            .starts_with(dir.to_str().unwrap())
    );
    let (md, _) = reports(&dir);
    assert!(md.contains("only words") && !md.contains("## Translations"));

    let (code, v) = e.json(&[
        "eval",
        "--only",
        "translate",
        "--limit",
        "1",
        "--out",
        e.t.dir.path().join("t").to_str().unwrap(),
    ]);
    assert_eq!(code, 0);
    assert_eq!(v["done"], 6);
}

#[test]
fn bad_arguments_and_no_model() {
    let e = env();
    assert_eq!(e.run(&["eval", "--limit", "0"]).0, 2);
    assert_eq!(e.run(&["eval", "--only", "words"]).0, 2);
    let bare = Env::with_dicts();
    let (code, _, err) = bare.run(&["eval", "--limit", "1"]);
    assert_eq!(code, 6, "{err}");
}

#[cfg(unix)]
#[test]
fn ctrl_c_writes_an_incomplete_report() {
    let e = Env::with_dicts();
    e.model("tiny");
    e.set_script(&Script {
        fallback: Some(ScriptedTurn::slow(&["I am reading."], 300)),
        ..Script::default()
    });
    let out = e.t.dir.path().join("r");
    let child = e.spawn(&[
        "eval",
        "--only",
        "translate",
        "--limit",
        "3",
        "--out",
        out.to_str().unwrap(),
    ]);
    std::thread::sleep(Duration::from_millis(800));
    common::interrupt(&child);
    let (code, _, err) = finish(child);
    assert_eq!(code, 130, "{err}");
    assert!(err.contains("Stopped: the report covers"), "{err}");
    let (md, jsonl) = reports(&out);
    let done = jsonl.lines().count();
    assert!((1..18).contains(&done), "{done}");
    assert!(
        md.contains(&format!("**incomplete**: stopped after {done} of 18 items")),
        "{md}"
    );
}

// ------------------------------------------------------------------ 007 Story 3 (T056)

mod compare_007 {
    use super::*;

    fn files(dir: &std::path::Path, suffix: &str) -> Vec<std::path::PathBuf> {
        let mut v: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|f| f.path())
            .filter(|p| p.to_string_lossy().ends_with(suffix))
            .collect();
        v.sort();
        v
    }

    #[test]
    fn summaries_and_comparison() {
        let e = Env::with_dicts();
        e.model("tiny").translation_model("transl");
        e.set_script(&eval_script());
        let out = e.t.dir.path().join("r");
        let o = out.to_str().unwrap();
        let (code, v) = e.json(&["eval", "--limit", "1", "--out", o]);
        assert_eq!(code, 0, "{v}");
        assert_eq!(v["kind"], "general");
        let general = std::path::PathBuf::from(v["summary"].as_str().unwrap());
        assert!(general.to_string_lossy().ends_with("-tiny.summary.json"));
        let s: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&general).unwrap()).unwrap();
        assert_eq!(s["explanations_supported"], true);
        assert_eq!(s["words"].as_array().unwrap().len(), 3);

        let (code, stdout, err) = e.run(&["eval", "--model", "transl", "--limit", "1", "--out", o]);
        assert_eq!(code, 0, "{err}");
        assert!(
            stdout.contains("Words: not supported by this model (translation-only)."),
            "{stdout}"
        );
        assert!(err.contains("(6 items)"), "{err}");
        let (code, _, err) = e.run(&["eval", "--model", "transl", "--only", "explain", "--out", o]);
        assert_eq!(code, 2, "{err}");

        // Arguments: the summary, a .md report and a .jsonl report.
        let md = files(&out, "-transl.md").pop().unwrap();
        let jsonl = files(&out, "-tiny.jsonl").pop().unwrap();
        let (code, stdout, err) = e.run(&[
            "eval",
            "compare",
            general.to_str().unwrap(),
            md.to_str().unwrap(),
            "--out",
            o,
        ]);
        assert_eq!(code, 0, "{err}");
        assert!(
            stdout.starts_with("| Direction | tiny | transl |"),
            "{stdout}"
        );
        assert!(
            stdout.contains("| Words ru | 2/2 structured")
                || stdout.contains("| Words ru | 1/1 structured"),
            "{stdout}"
        );
        assert!(stdout.contains("| not supported |"), "{stdout}");
        assert_eq!(files(&out, "-compare.md").len(), 1);
        assert!(err.contains("Comparison: "), "{err}");

        // A stem works too; --json shape.
        let stem = jsonl
            .to_str()
            .unwrap()
            .strip_suffix(".jsonl")
            .unwrap()
            .to_owned();
        let (code, v) = e.json(&[
            "eval",
            "compare",
            &stem,
            jsonl.to_str().unwrap(),
            "--out",
            o,
        ]);
        assert_eq!(code, 0, "{v}");
        assert_eq!(v["set_version"], 1);
        assert_eq!(v["models"].as_array().unwrap().len(), 2);
        assert_eq!(v["rows"][0]["key"], "zh>en");

        // Errors.
        let (code, _, err) = e.run(&["eval", "compare", general.to_str().unwrap()]);
        assert_eq!(code, 2, "one report: {err}");
        let (code, _, err) = e.run(&[
            "eval",
            "compare",
            general.to_str().unwrap(),
            "/nonexistent/x.md",
        ]);
        assert_eq!(code, 4, "{err}");
        assert!(
            err.contains("/nonexistent/x.md: no summary (re-run eval with this version)"),
            "{err}"
        );
        let mut other: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&general).unwrap()).unwrap();
        other["header"]["eval_set"] = 2.into();
        let v2 = out.join("v2.summary.json");
        std::fs::write(&v2, other.to_string()).unwrap();
        let (code, _, err) = e.run(&[
            "eval",
            "compare",
            general.to_str().unwrap(),
            v2.to_str().unwrap(),
        ]);
        assert_eq!(code, 2, "{err}");
        assert!(
            err.contains("reports use different eval sets: v1, v2"),
            "{err}"
        );
    }
}

// ------------------------------------------------------------------ 008: the writing set

/// Parts the texts do not have are answered with "", the others with words that are there.
fn writing_env() -> Env {
    let e = Env::new();
    e.model("tiny");
    let rule = |contains: &str, answer: &str| ScriptedRule {
        contains: contains.into(),
        seq2seq: false,
        turn: ScriptedTurn::text(&[answer]),
    };
    e.set_script(&Script {
        rules: vec![
            rule("What kind of text", "request"),
            rule(
                "- by_when:",
                r#"{"what":"","who":"","by_when":"","thanks":"","main_message":""}"#,
            ),
            rule(
                "You judge the tone",
                r#"{"words":"","tone":"fits","reason":"Fine."}"#,
            ),
            rule(
                "Moving in September costs 11,500 euros because",
                r#"{"first":"Moving in June costs 14,000 euros.","second":"The move in June needs 14,000 euros from the budget.","same":"yes"}"#,
            ),
            rule(
                "You check a report",
                r#"{"first":"","second":"","same":"no"}"#,
            ),
            rule("You check English grammar", "[]"),
            rule("Problem:", r#"{"wordings":["It is better now."]}"#),
        ],
        fallback: Some(ScriptedTurn::text(&["not readable"])),
        ..Script::default()
    });
    e
}

#[test]
fn writing_set_has_its_own_report() {
    let e = writing_env();
    let dir = e.t.dir.path().join("w");
    let out = dir.to_str().unwrap();
    let (code, stdout, err) = e.run(&["eval", "--only", "write", "--limit", "2", "--out", out]);
    assert_eq!(code, 0, "{err}");
    assert!(err.contains("writing set v1"), "{err}");
    assert!(err.contains("[1/14] r1 (request)"), "{err}");
    assert!(stdout.starts_with("| Writing check |"), "{stdout}");
    // r1 misses `by_when`; r2 and the others are complete or are not.
    assert!(
        stdout.contains("| Missing parts found, dev | 1/1 (100%) |"),
        "{stdout}"
    );
    assert!(stdout.contains("| Complete texts with a false part, dev | 1/1 (100%) |"));
    assert!(stdout.contains("| Missing parts found, held out |"));
    assert!(stdout.contains("| Grammar mistakes found | 0/"));
    let (md, jsonl) = reports(&dir);
    assert!(
        md.contains("# OfflineGloss writing evaluation report"),
        "{md}"
    );
    assert!(md.contains("partial: first 2 texts"));
    assert!(stdout.contains("| Places with a wording | 2/2 (100%) |"));
    assert!(md.contains("| It is better now. | |"), "{md}");
    assert_eq!(jsonl.lines().count(), 14);
    // 010: the long texts have rows of their own.
    assert!(stdout.contains("| Texts, long | 2 |"), "{stdout}");
    assert!(
        stdout.contains("| Planted repeated sections found, long |"),
        "{stdout}"
    );
    // The scripted model names the sections of o1, and says "no" to the others.
    assert!(
        stdout.contains("| Repeated sections found | 1/4 (25%) |"),
        "{stdout}"
    );
    assert!(
        stdout.contains("| Reports with a false repetition | – |"),
        "{stdout}"
    );
    assert!(
        md.contains("| o1 | dev | Costs / Budget | Costs / Budget |"),
        "{md}"
    );
    assert!(
        md.contains("| o2 | dev | Problems / Risks | **–** |"),
        "{md}"
    );
    let v: serde_json::Value = serde_json::from_str(jsonl.lines().next().unwrap()).unwrap();
    assert_eq!((&v["kind"], &v["id"]), (&"text".into(), &"r1".into()));
    assert_eq!(v["answers"][0]["raw"], "request");

    let (code, v) = e.json(&["eval", "--only", "write", "--limit", "1", "--out", out]);
    assert_eq!(code, 0);
    assert_eq!((&v["kind"], &v["done"]), (&"write".into(), &7.into()));
}

#[test]
fn writing_runs_compare_only_with_writing_runs() {
    let e = writing_env();
    let summary = |only: &str, dir: &str| {
        let out = e.t.dir.path().join(dir);
        let o = out.to_str().unwrap();
        let (code, v) = e.json(&["eval", "--only", only, "--limit", "1", "--out", o]);
        assert_eq!(code, 0, "{v}");
        v["summary"].as_str().unwrap().to_owned()
    };
    let (a, b) = (summary("write", "a"), summary("write", "b"));
    let t = summary("translate", "t");
    let out = e.t.dir.path().join("c");
    let out = out.to_str().unwrap();
    let (code, stdout, err) = e.run(&["eval", "compare", &a, &b, "--out", out]);
    assert_eq!(code, 0, "{err}");
    assert!(
        stdout.starts_with("| Writing check | tiny | tiny |"),
        "{stdout}"
    );
    assert!(stdout.contains("| Prompt version |"));
    let (code, v) = e.json(&["eval", "compare", &a, &b, "--out", out]);
    assert_eq!(code, 0);
    assert_eq!(v["models"].as_array().unwrap().len(), 2);

    let (code, _, err) = e.run(&["eval", "compare", &a, &t, "--out", out]);
    assert_eq!(code, 2);
    assert!(err.contains("different kinds"), "{err}");
}

#[test]
fn a_translation_model_cannot_check_texts() {
    let e = Env::new();
    e.translation_model("mt");
    let (code, _, err) = e.run(&["eval", "--only", "write", "--model", "mt"]);
    assert_eq!(code, 2);
    assert!(err.contains("cannot check texts"), "{err}");
}

/// 009 T044: the phrase set with the fixture thesaurus and idiom dictionary.
fn phrase_env() -> Env {
    let e = Env::new();
    offlinegloss_core::test_util::install_phrase_fixtures(&e.t.paths).unwrap();
    e.model("tiny");
    let rule = |contains: &str, answer: &str| ScriptedRule {
        contains: contains.into(),
        seq2seq: false,
        turn: ScriptedTurn::text(&[answer]),
    };
    e.set_script(&Script {
        rules: vec![
            rule(
                "Marked word: \"address\"",
                r#"{"results":[{"text":"tackle","register":"neutral","sentence":"We need to tackle the billing problem."},{"text":"fix","register":"neutral","sentence":"We must fix the billing problem."}]}"#,
            ),
            rule("Marked word: \"quick\"", "not readable"),
            rule(
                "Idea: \"stop trying\"",
                r#"{"results":[{"kind":"idiom","text":"start from scratch","meaning":"begin with nothing","register":"informal","example":"We started from scratch."},{"kind":"phrasal_verb","text":"reboot","meaning":"start again","register":"neutral","example":"Reboot the plan."},{"kind":"saying","text":"Rome was not built in a day.","meaning":"big things take time","register":"neutral","example":"Be patient."}]}"#,
            ),
        ],
        fallback: Some(ScriptedTurn::text(&["not readable"])),
        ..Script::default()
    });
    e
}

#[test]
fn phrase_set_has_its_own_report_and_rating_sheet() {
    let e = phrase_env();
    let dir = e.t.dir.path().join("p");
    let out = dir.to_str().unwrap();
    let (code, stdout, err) = e.run(&["eval", "--only", "phrase", "--limit", "1", "--out", out]);
    assert_eq!(code, 0, "{err}");
    assert!(err.contains("phrase set v1"), "{err}");
    assert!(!err.contains("eval set v1"), "{err}");
    assert!(err.contains("[1/5] word \"issues\""), "{err}");
    assert!(err.contains("[5/5] sentence [quick]"), "{err}");
    assert!(stdout.starts_with("| Phrase finder |"), "{stdout}");
    for row in [
        "| Words with synonyms | 1/1 (100%) |",
        "| Inflected forms resolved | 1/1 (100%) |",
        // The unreadable answer for "quick" (asked twice).
        "| Usable answers | 3/4 (75%) |",
        "| Idioms, phrasal verbs, sayings confirmed | 2/2 (100%) |",
        "| Phrasal verbs relabelled | 2 |",
        "| Dropped: sentence changed outside the word | 1 |",
        "| Dropped: saying no dictionary lists | 2 |",
    ] {
        assert!(stdout.contains(row), "{row} in:\n{stdout}");
    }
    let (md, jsonl) = reports(&dir);
    assert!(
        md.contains("# OfflineGloss phrase finder evaluation report"),
        "{md}"
    );
    assert!(md.contains("## Rating sheet: ideas"));
    assert!(
        md.contains(
            "| dev | start again from the beginning | idiom | start from scratch | informal | begin with nothing | yes | | | |"
        ),
        "{md}"
    );
    assert!(
        md.contains(
            "| dev | address | tackle | neutral | We need to tackle the billing problem. | |"
        ),
        "{md}"
    );
    assert!(md.contains("| held out | quick | **error:**"), "{md}");
    assert_eq!(jsonl.lines().count(), 5);
    let first: serde_json::Value = serde_json::from_str(jsonl.lines().next().unwrap()).unwrap();
    assert_eq!(first["type"], "word");
    assert_eq!(first["base_form"], "issue");

    let (code, v) = e.json(&["eval", "--only", "phrase", "--limit", "1", "--out", out]);
    assert_eq!(code, 0);
    assert_eq!((&v["kind"], &v["done"]), (&"phrase".into(), &5.into()));
    let s = v["summary"].as_str().unwrap().to_owned();
    let (code, _, err) = e.run(&["eval", "compare", &s, &s, "--out", out]);
    assert_eq!(code, 2);
    assert!(err.contains("cannot be compared yet"), "{err}");
}

#[test]
fn a_translation_model_cannot_find_phrases() {
    let e = Env::new();
    e.translation_model("mt");
    let (code, _, err) = e.run(&["eval", "--only", "phrase", "--model", "mt"]);
    assert_eq!(code, 2);
    assert!(err.contains("cannot find phrases"), "{err}");
}
