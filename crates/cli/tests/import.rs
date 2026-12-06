//! T050: `dict import` (spec US3 scenarios 1, 2, 4; contracts/cli.md).

use assert_cmd::Command;
use offlinegloss_core::test_util::{StardictSpec, TestData, write_stardict};

fn run(t: &TestData, args: &[&str]) -> (i32, String, String) {
    let o = Command::cargo_bin("offlinegloss")
        .unwrap()
        .arg("--data-dir")
        .arg(t.paths.data_dir())
        .args(["--color", "never"])
        .env("OFFLINEGLOSS_CONFIG", t.dir.path().join("config.toml"))
        .env_remove("OFFLINEGLOSS_DATA_DIR")
        .args(args)
        .output()
        .unwrap();
    (
        o.status.code().unwrap(),
        String::from_utf8(o.stdout).unwrap(),
        String::from_utf8(o.stderr).unwrap(),
    )
}

fn fixture(t: &TestData, spec: &StardictSpec) -> String {
    let dir = t.dir.path().join("src");
    std::fs::create_dir_all(&dir).unwrap();
    write_stardict(&dir, "dict", spec)
        .to_string_lossy()
        .into_owned()
}

#[test]
fn import_then_lookup_renders_html_as_text() {
    let t = TestData::new();
    let ifo = fixture(&t, &StardictSpec::html());
    let (code, out, err) = run(&t, &["dict", "import", &ifo]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(
        out.trim(),
        "Imported Test StarDict Russian-English: 3 entries (0 skipped) as 'test-stardict-russian-english'."
    );

    let (code, out, _) = run(&t, &["lookup", "книга"]);
    assert_eq!(code, 0);
    assert!(!out.contains('<'), "markup removed: {out}");
    assert!(
        out.contains("  1) book\n  2) volume\n"),
        "line breaks kept: {out}"
    );
    assert!(out.contains("Test StarDict Russian-English"));

    let (_, out, _) = run(&t, &["--json", "dict", "list"]);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["dictionaries"][0]["origin"], "stardict");
    assert_eq!(v["dictionaries"][0]["entries"], 3);
}

#[test]
fn json_summary_and_id_override() {
    let t = TestData::new();
    let ifo = fixture(&t, &StardictSpec::text());
    let (code, out, _) = run(&t, &["--json", "dict", "import", &ifo, "--id", "plain"]);
    assert_eq!(code, 0);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["id"], "plain");
    assert_eq!(
        (v["entries"].as_u64(), v["skipped"].as_u64()),
        (Some(2), Some(1))
    );
}

#[test]
fn duplicate_without_tty_exits_5_and_replace_works() {
    let t = TestData::new();
    let ifo = fixture(&t, &StardictSpec::html());
    assert_eq!(run(&t, &["dict", "import", &ifo]).0, 0);

    let (code, out, _) = run(&t, &["--json", "dict", "import", &ifo]);
    assert_eq!(code, 5);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["error"]["code"], "conflict");

    let mut smaller = StardictSpec::html();
    smaller.articles.truncate(1);
    smaller.synonyms.clear();
    let ifo = fixture(&t, &smaller);
    let (code, _, err) = run(&t, &["dict", "import", &ifo, "--replace"]);
    assert_eq!(code, 0, "{err}");
    let (_, out, _) = run(&t, &["--json", "dict", "list"]);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["dictionaries"].as_array().unwrap().len(), 1);
    assert_eq!(v["dictionaries"][0]["entries"], 1);
}

#[test]
fn missing_file_is_data_error_naming_it() {
    let t = TestData::new();
    let ifo = fixture(&t, &StardictSpec::html());
    std::fs::remove_file(ifo.replace(".ifo", ".idx")).unwrap();
    let (code, _, err) = run(&t, &["dict", "import", &ifo]);
    assert_eq!(code, 4);
    assert!(err.contains("dict.idx"), "{err}");
    let (_, out, _) = run(&t, &["--json", "dict", "list"]);
    assert!(
        out.contains("\"dictionaries\": []") || out.contains("\"dictionaries\":[]"),
        "{out}"
    );
}
