//! 002 T065: `eval` with the scripted engine (contracts/cli.md `eval`).

mod common;

use std::time::Duration;

use common::{Env, finish};
use offlinegloss_core::test_util::llm::{Script, ScriptedTurn, eval_script};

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
