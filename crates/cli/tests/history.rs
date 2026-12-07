//! T057: history, favorites and config from the CLI (quickstart.md §6,
//! contracts/cli.md "History & favorites").

use assert_cmd::Command;
use offlinegloss_core::test_util::TestData;
use serde_json::Value;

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

fn json(t: &TestData, args: &[&str]) -> Value {
    let mut a = vec!["--json"];
    a.extend_from_slice(args);
    let (_, out, err) = run(t, &a);
    serde_json::from_str(&out).unwrap_or_else(|e| panic!("{e}: {out} / {err}"))
}

fn history(t: &TestData) -> Vec<(String, i64)> {
    json(t, &["history", "list"])["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| {
            (
                i["query"].as_str().unwrap().to_owned(),
                i["count"].as_i64().unwrap(),
            )
        })
        .collect()
}

#[test]
fn quickstart_sequence() {
    let t = TestData::with_fixtures();
    for q in ["книга", "图书馆", "книга"] {
        assert_eq!(run(&t, &["lookup", q]).0, 0);
    }
    assert_eq!(history(&t), [("книга".into(), 2), ("图书馆".into(), 1)]);

    let v = json(&t, &["history", "list"]);
    let first = &v["items"][0];
    assert_eq!(first["lang"], "ru");
    for k in ["first_at", "last_at"] {
        assert!(first[k].as_str().unwrap().ends_with('Z'), "{k}");
    }

    let (code, out, _) = run(&t, &["history", "list"]);
    assert_eq!(code, 0);
    let lines: Vec<&str> = out.lines().collect();
    assert!(
        lines[0].contains("QUERY") && lines[1].ends_with("книга") && lines[1].contains(" 2 "),
        "{out}"
    );

    assert_eq!(json(&t, &["fav", "add", "книга"])["added"], true);
    assert_eq!(json(&t, &["fav", "add", "книга"])["added"], false);
    assert_eq!(run(&t, &["history", "clear", "--yes"]).0, 0);
    assert!(history(&t).is_empty());
    let favs = json(&t, &["fav", "list"]);
    assert_eq!(favs["items"][0]["query"], "книга");
    assert_eq!(favs["items"][0]["lang"], "ru");
    assert_eq!(favs["items"][0]["dict_installed"], true);

    assert_eq!(run(&t, &["config", "set", "history.enabled", "false"]).0, 0);
    assert_eq!(run(&t, &["lookup", "книга"]).0, 0);
    assert!(history(&t).is_empty());
    assert_eq!(
        json(&t, &["config", "get", "history.enabled"])["value"],
        false
    );
}

#[test]
fn pinyin_lookups_are_recorded_as_chinese() {
    let t = TestData::with_fixtures();
    run(&t, &["lookup", "tushuguan"]);
    run(&t, &["lookup", "library"]);
    let v = json(&t, &["history", "list"]);
    let langs: Vec<(&str, &str)> = v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| (i["query"].as_str().unwrap(), i["lang"].as_str().unwrap()))
        .collect();
    assert_eq!(langs, [("library", "en"), ("tushuguan", "zh")]);
}

#[test]
fn not_found_and_no_history_flag_record_nothing() {
    let t = TestData::with_fixtures();
    assert_eq!(run(&t, &["lookup", "qqqqzz"]).0, 1);
    assert_eq!(run(&t, &["--no-history", "lookup", "book"]).0, 0);
    assert!(history(&t).is_empty());
}

#[test]
fn history_delete_and_search() {
    let t = TestData::with_fixtures();
    for q in ["книга", "книжка", "book"] {
        run(&t, &["lookup", q]);
    }
    let found = json(&t, &["history", "list", "--search", "кни"]);
    assert_eq!(found["items"].as_array().unwrap().len(), 2);
    assert_eq!(json(&t, &["history", "delete", "книжка"])["deleted"], 1);
    let (code, out, _) = run(&t, &["--json", "history", "delete", "книжка"]);
    assert_eq!(code, 1);
    assert!(out.contains("not_found"));
    assert_eq!(history(&t).len(), 2);
    // Clearing without --yes in a script is refused.
    assert_eq!(run(&t, &["history", "clear"]).0, 2);
    assert_eq!(history(&t).len(), 2);
}

#[test]
fn favorite_entry_of_removed_dictionary() {
    let t = TestData::with_fixtures();
    let (code, _, err) = run(&t, &["fav", "add", "книга", "--dict", "test-ru-en"]);
    assert_eq!(code, 2, "--dict requires --headword: {err}");
    run(
        &t,
        &[
            "fav",
            "add",
            "книга",
            "--dict",
            "test-ru-en",
            "--headword",
            "книга",
        ],
    );
    run(&t, &["dict", "remove", "test-ru-en", "--yes"]);
    let favs = json(&t, &["fav", "list"]);
    assert_eq!(favs["items"][0]["dict_id"], "test-ru-en");
    assert_eq!(favs["items"][0]["dict_installed"], false);
    let (_, out, _) = run(&t, &["fav", "list"]);
    assert!(out.contains("dictionary not installed"), "{out}");
    assert_eq!(
        run(
            &t,
            &[
                "fav",
                "remove",
                "книга",
                "--dict",
                "test-ru-en",
                "--headword",
                "книга"
            ]
        )
        .0,
        0
    );
    assert_eq!(json(&t, &["fav", "list"])["items"], serde_json::json!([]));
}

#[test]
fn config_get_set_validation() {
    let t = TestData::new();
    assert_eq!(
        json(&t, &["config", "get", "catalog_url"])["value"],
        "https://github.com/kvantos/offlinegloss/releases/download/dicts-latest/catalog.json"
    );
    assert_eq!(
        run(
            &t,
            &["config", "set", "catalog_url", "http://example.org/c.json"]
        )
        .0,
        2
    );
    assert_eq!(
        run(
            &t,
            &["config", "set", "catalog_url", "https://example.org/c.json"]
        )
        .0,
        0
    );
    assert_eq!(
        json(&t, &["config", "get", "catalog_url"])["value"],
        "https://example.org/c.json"
    );
    assert_eq!(run(&t, &["config", "set", "catalog_url", ""]).0, 0);
    assert!(
        json(&t, &["config", "get", "catalog_url"])["value"]
            .as_str()
            .unwrap()
            .contains("dicts-latest")
    );

    assert_eq!(
        run(&t, &["config", "set", "output.color", "sometimes"]).0,
        2
    );
    assert_eq!(run(&t, &["config", "set", "output.color", "never"]).0, 0);
    assert_eq!(run(&t, &["config", "set", "history.enabled", "maybe"]).0, 2);
    assert_eq!(
        run(&t, &["config", "set", "data_dir", "relative/path"]).0,
        2
    );
    let (code, _, err) = run(&t, &["config", "get", "nope"]);
    assert_eq!(code, 2);
    assert!(err.contains("history.enabled"), "{err}");

    let file = std::fs::read_to_string(t.dir.path().join("config.toml")).unwrap();
    assert!(file.contains("color = \"never\""), "{file}");
    assert!(!file.contains("catalog_url"), "{file}");
}
