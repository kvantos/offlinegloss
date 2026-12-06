//! T027: CLI lookup/suggest (contracts/cli.md "Lookup"), against fixture
//! dictionaries in a temporary data directory. No network.

use assert_cmd::Command;
use offlinegloss_core::test_util::TestData;

fn cli(t: &TestData) -> Command {
    let mut c = Command::cargo_bin("offlinegloss").unwrap();
    c.arg("--data-dir")
        .arg(t.paths.data_dir())
        .arg("--color")
        .arg("never")
        .env("OFFLINEGLOSS_CONFIG", t.dir.path().join("config.toml"))
        .env_remove("OFFLINEGLOSS_DATA_DIR");
    c
}

fn run(t: &TestData, args: &[&str]) -> (i32, String, String) {
    let o = cli(t).args(args).output().unwrap();
    (
        o.status.code().unwrap(),
        String::from_utf8(o.stdout).unwrap(),
        String::from_utf8(o.stderr).unwrap(),
    )
}

#[test]
fn lookup_form_human() {
    let t = TestData::with_fixtures();
    let (code, out, _) = run(&t, &["lookup", "книгами"]);
    assert_eq!(code, 0);
    insta::assert_snapshot!(out);
}

#[test]
fn lookup_pinyin_human() {
    let t = TestData::with_fixtures();
    let (code, out, _) = run(&t, &["lookup", "tushuguan"]);
    assert_eq!(code, 0);
    insta::assert_snapshot!(out);
}

#[test]
fn lookup_two_dictionaries_human() {
    let t = TestData::with_fixtures();
    let (code, out, _) = run(&t, &["lookup", "tan"]);
    assert_eq!(code, 0);
    insta::assert_snapshot!(out);
}

#[test]
fn lookup_form_json() {
    let t = TestData::with_fixtures();
    let (code, out, _) = run(&t, &["--json", "lookup", "книгами"]);
    assert_eq!(code, 0);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    insta::assert_json_snapshot!(v);
}

#[test]
fn suggest_human_and_json() {
    let t = TestData::with_fixtures();
    let (code, out, _) = run(&t, &["suggest", "кни"]);
    assert_eq!((code, out.as_str()), (0, "книга\nкнижка\n"));
    let (code, out, _) = run(&t, &["--json", "suggest", "кни"]);
    assert_eq!(code, 0);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(
        v,
        serde_json::json!({"prefix": "кни", "suggestions": ["книга", "книжка"]})
    );
}

#[test]
fn not_found_exits_1_with_suggestions() {
    let t = TestData::with_fixtures();
    let (code, out, _) = run(&t, &["lookup", "библиотекарша"]);
    assert_eq!(code, 1);
    assert_eq!(
        out,
        "Not found: библиотекарша\nDid you mean: библиотекарь\n"
    );

    let (code, out, _) = run(&t, &["--json", "lookup", "библиотекарша"]);
    assert_eq!(code, 1);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["hits"], serde_json::json!([]));
    assert_eq!(v["suggestions"], serde_json::json!(["библиотекарь"]));
}

#[test]
fn empty_query_is_usage_error() {
    let t = TestData::with_fixtures();
    let (code, out, err) = run(&t, &["lookup", "  "]);
    assert_eq!(code, 2);
    assert!(out.is_empty());
    assert!(err.contains("must not be empty"), "{err}");

    let (code, out, _) = run(&t, &["--json", "lookup", ""]);
    assert_eq!(code, 2);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["error"]["code"], "usage");
}

#[test]
fn missing_argument_is_usage_error() {
    let t = TestData::new();
    assert_eq!(run(&t, &["lookup"]).0, 2);
}

#[test]
fn lang_and_dict_filters() {
    let t = TestData::with_fixtures();
    let (_, out, _) = run(&t, &["--json", "lookup", "tan", "--lang", "en"]);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["hits"].as_array().unwrap().len(), 1);
    assert_eq!(v["hits"][0]["dict_id"], "test-en");

    let (code, _, _) = run(&t, &["lookup", "книга", "--dict", "test-en"]);
    assert_eq!(code, 1);
    assert_eq!(run(&t, &["lookup", "x", "--lang", "de"]).0, 2);
}

#[test]
fn no_dictionaries_hint() {
    let t = TestData::new();
    let (code, _, err) = run(&t, &["lookup", "книга"]);
    assert_eq!(code, 1);
    assert!(err.contains("No dictionaries"), "{err}");
}

#[test]
fn unimplemented_groups_are_usage_errors() {
    let t = TestData::new();
    let (code, _, err) = run(&t, &["history", "list"]);
    assert_eq!(code, 2);
    assert!(err.contains("not implemented yet"), "{err}");
}

#[test]
fn unwritable_data_dir_names_path() {
    let t = TestData::new();
    let file = t.dir.path().join("not-a-dir");
    std::fs::write(&file, b"").unwrap();
    let o = Command::cargo_bin("offlinegloss")
        .unwrap()
        .env("OFFLINEGLOSS_CONFIG", t.dir.path().join("config.toml"))
        .arg("--data-dir")
        .arg(file.join("data"))
        .args(["lookup", "x"])
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(4));
    assert!(String::from_utf8_lossy(&o.stderr).contains("not-a-dir"));
}
