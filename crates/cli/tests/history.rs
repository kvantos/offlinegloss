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

// ------------------------------------------------------------------ 002 AI items (T071)

mod common;

mod ai {
    use super::common::Env;
    use offlinegloss_core::test_util::llm::eval_script;

    fn env() -> Env {
        let e = Env::with_dicts();
        e.model("tiny");
        e.set_script(&eval_script());
        e
    }

    fn ids(e: &Env, kind: &str) -> Vec<i64> {
        let (_, v) = e.json(&["history", "list", "--kind", kind]);
        v["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|i| i["id"].as_i64())
            .collect()
    }

    #[test]
    fn completed_results_are_recorded_and_listed_by_kind() {
        let e = env();
        assert_eq!(e.run(&["lookup", "книга"]).0, 0);
        std::thread::sleep(std::time::Duration::from_millis(3));
        assert_eq!(e.run(&["translate", "--to", "en", "Я читаю."]).0, 0);
        std::thread::sleep(std::time::Duration::from_millis(3));
        assert_eq!(
            e.run(&["explain", "книгами", "--context", "Он пришёл с книгами."])
                .0,
            0
        );

        let (code, v) = e.json(&["history", "list"]);
        assert_eq!(code, 0);
        let items = v["items"].as_array().unwrap();
        let kinds: Vec<&str> = items.iter().map(|i| i["kind"].as_str().unwrap()).collect();
        assert_eq!(kinds, ["explain", "translate", "lookup"]);
        // 001 fields stay for lookups; AI rows add kind, id, langs, result, model.
        let lookup = &items[2];
        for k in ["query", "lang", "first_at", "last_at", "count"] {
            assert!(!lookup[k].is_null(), "{k}");
        }
        let tr = &items[1];
        assert_eq!(tr["query"], "Я читаю.");
        assert_eq!(tr["source_lang"], "ru");
        assert_eq!(tr["target_lang"], "en");
        assert_eq!(tr["result"], "I am reading.");
        assert_eq!(tr["model"], "tiny");
        assert!(tr["id"].is_i64());
        assert_eq!(items[0]["result"], "книга (noun): book");
        assert_eq!(items[0]["context"], "Он пришёл с книгами.");

        assert_eq!(ids(&e, "translate").len(), 1);
        assert_eq!(ids(&e, "explain").len(), 1);
        let (_, v) = e.json(&["history", "list", "--kind", "lookup"]);
        assert_eq!(v["items"].as_array().unwrap().len(), 1);

        let (_, out, _) = e.run(&["history", "list"]);
        let header = out.lines().next().unwrap();
        assert!(
            header.contains("KIND") && header.contains("QUERY"),
            "{header}"
        );
        assert!(out.contains("Я читаю. → I am reading."), "{out}");
        assert!(out.contains("ru→en"));
    }

    #[test]
    fn show_delete_and_favorites() {
        let e = env();
        e.run(&["translate", "--to", "en", "Я читаю."]);
        e.run(&["explain", "книгами", "--context", "Он пришёл с книгами."]);
        let tr = ids(&e, "translate")[0];
        let ex = ids(&e, "explain")[0];

        let (code, out, _) = e.run(&["history", "show", &tr.to_string()]);
        assert_eq!(code, 0);
        assert!(
            out.contains("Я читаю.") && out.contains("I am reading."),
            "{out}"
        );
        let (code, out, _) = e.run(&["history", "show", &ex.to_string()]);
        assert_eq!(code, 0);
        assert!(
            out.contains("книгами → книга"),
            "dictionary entries kept: {out}"
        );
        assert!(
            out.contains("── AI explanation (tiny) ──") && out.contains("1. book"),
            "{out}"
        );
        let (_, v) = e.json(&["history", "show", &ex.to_string()]);
        assert_eq!(v["explanation"]["explanation"]["lemma"], "книга");
        assert_eq!(v["prompt_version"], 1);
        assert_eq!(e.run(&["history", "show", "999"]).0, 1);

        // Favorites: both kinds in one list.
        assert_eq!(e.run(&["fav", "add", "книга"]).0, 0);
        std::thread::sleep(std::time::Duration::from_millis(3));
        let (code, v) = e.json(&["fav", "add", "--id", &tr.to_string()]);
        assert_eq!(code, 0);
        assert_eq!(v["added"], true);
        assert_eq!(
            e.json(&["fav", "add", "--id", &tr.to_string()]).1["added"],
            false
        );
        let (_, v) = e.json(&["fav", "list"]);
        let kinds: Vec<&str> = v["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["kind"].as_str().unwrap())
            .collect();
        assert_eq!(kinds.len(), 2);
        assert!(
            kinds.contains(&"word") && kinds.contains(&"translate"),
            "{kinds:?}"
        );
        let (_, out, _) = e.run(&["fav", "list"]);
        assert!(
            out.contains("Я читаю. → I am reading.") && out.contains("книга"),
            "{out}"
        );
        assert_eq!(e.run(&["fav", "add", "--id", "999"]).0, 1);
        assert_eq!(
            e.run(&["fav", "add", "книга", "--id", "1"]).0,
            2,
            "conflicting arguments"
        );

        // Clear keeps favorites; delete --id removes one item.
        assert_eq!(e.run(&["history", "clear", "--yes"]).0, 0);
        assert_eq!(ids(&e, "all"), [tr]);
        assert_eq!(e.run(&["fav", "remove", "--id", &tr.to_string()]).0, 0);
        let (_, v) = e.json(&["fav", "list"]);
        assert_eq!(v["items"].as_array().unwrap().len(), 1);
        assert_eq!(
            e.json(&["history", "delete", "--id", &tr.to_string()]).1["deleted"],
            1
        );
        assert!(ids(&e, "all").is_empty());
        assert_eq!(e.run(&["history", "delete", "--id", &tr.to_string()]).0, 1);
    }

    #[test]
    fn history_off_records_nothing() {
        let e = env();
        e.run(&["--no-history", "translate", "--to", "en", "Я читаю."]);
        e.config("[model]\nactive = \"tiny\"\n[history]\nenabled = false\n");
        e.run(&["explain", "книгами"]);
        e.run(&["translate", "--to", "en", "Я читаю."]);
        assert!(ids(&e, "all").is_empty());
    }

    #[test]
    fn interactive_session_records_each_line() {
        let e = env();
        let (code, _, err) = e.run_with_stdin(&["translate", "-i", "--to", "en"], "Привет\nПока\n");
        assert_eq!(code, 0, "{err}");
        assert_eq!(ids(&e, "translate").len(), 2);
    }
}

/// 007 T009: `translate.model` and `model.by_language.<lang>` (contracts/cli.md `config`).
#[test]
fn config_model_roles() {
    let t = TestData::new();
    assert_eq!(
        json(&t, &["config", "get", "translate.model"])["value"],
        Value::Null
    );
    assert_eq!(
        json(&t, &["config", "get", "model.by_language.zh"])["value"],
        Value::Null
    );
    assert_eq!(
        json(&t, &["config", "get", "model.catalog_url"])["value"],
        "https://github.com/kvantos/offlinegloss/releases/download/models-latest/models-v2.json"
    );

    assert_eq!(
        run(
            &t,
            &["config", "set", "translate.model", "madlad400-3b-q4km"]
        )
        .0,
        0
    );
    assert_eq!(
        run(
            &t,
            &["config", "set", "model.by_language.zh", "qwen3.5-4b-q4km"]
        )
        .0,
        0
    );
    assert_eq!(
        json(&t, &["config", "get", "translate.model"])["value"],
        "madlad400-3b-q4km"
    );
    assert_eq!(
        json(&t, &["config", "get", "model.by_language.zh"])["value"],
        "qwen3.5-4b-q4km"
    );
    let file = std::fs::read_to_string(t.dir.path().join("config.toml")).unwrap();
    assert!(file.contains("[model.by_language]"), "{file}");

    let (code, _, err) = run(&t, &["config", "set", "model.by_language.de", "x1"]);
    assert_eq!(code, 2);
    assert!(err.contains("model.by_language.de"), "{err}");
    assert_eq!(
        run(&t, &["config", "set", "translate.model", "Bad Id"]).0,
        2
    );

    assert_eq!(run(&t, &["config", "set", "model.by_language.zh", ""]).0, 0);
    assert_eq!(run(&t, &["config", "set", "translate.model", ""]).0, 0);
    assert_eq!(
        json(&t, &["config", "get", "model.by_language.zh"])["value"],
        Value::Null
    );
    assert_eq!(
        json(&t, &["config", "get", "translate.model"])["value"],
        Value::Null
    );
}

/// 003 T013: `[server]` and `[remote]` keys (data-model.md §1; contracts/cli.md `config`).
#[test]
fn config_server_and_remote_keys() {
    let t = TestData::new();
    let get = |key: &str| json(&t, &["config", "get", key])["value"].clone();
    assert_eq!(get("server.listen"), "127.0.0.1:7737");
    assert_eq!(get("server.engine"), "local");
    assert_eq!(get("server.ollama_url"), "http://127.0.0.1:11434");
    assert_eq!(get("server.ollama_model"), Value::Null);
    assert_eq!(get("server.queue_wait_secs"), 10);
    assert_eq!(get("remote.url"), Value::Null);
    assert_eq!(get("remote.token"), Value::Null);

    for (key, bad) in [
        ("server.listen", "localhost"),
        ("server.engine", "llama"),
        ("server.ollama_url", "127.0.0.1:11434"),
        ("server.queue_wait_secs", "301"),
        ("remote.url", "192.168.1.20:7737"),
    ] {
        let (code, _, err) = run(&t, &["config", "set", key, bad]);
        assert_eq!(code, 2, "{key}={bad}: {err}");
        assert!(err.contains(key), "{err}");
    }

    for (key, value) in [
        ("server.listen", "0.0.0.0:7737, [::1]:7738"),
        ("server.engine", "ollama"),
        ("server.ollama_model", "qwen3:8b"),
        ("server.queue_wait_secs", "30"),
        ("remote.url", "http://192.168.1.20:7737/"),
        ("remote.token", "s3cret"),
    ] {
        assert_eq!(run(&t, &["config", "set", key, value]).0, 0, "{key}");
    }
    assert_eq!(get("server.listen"), "0.0.0.0:7737,[::1]:7738");
    assert_eq!(get("server.engine"), "ollama");
    assert_eq!(get("server.queue_wait_secs"), 30);
    assert_eq!(
        get("remote.url"),
        "http://192.168.1.20:7737",
        "trailing / dropped"
    );

    // The token is shown only with --reveal; the file is owner-only.
    assert_eq!(get("remote.token"), "(set)");
    let (_, out, _) = run(&t, &["config", "get", "remote.token"]);
    assert_eq!(out.trim(), "(set)");
    let (_, out, _) = run(&t, &["config", "get", "remote.token", "--reveal"]);
    assert_eq!(out.trim(), "s3cret");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(t.dir.path().join("config.toml"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    // Empty values reset.
    assert_eq!(run(&t, &["config", "set", "server.listen", ""]).0, 0);
    assert_eq!(get("server.listen"), "127.0.0.1:7737");
    assert_eq!(run(&t, &["config", "set", "remote.token", ""]).0, 0);
    assert_eq!(get("remote.token"), Value::Null);
}

/// 003 T034: items made through a server name it (`via host:port`, JSON `server`); the
/// server keeps no history (data-model.md §2 ai_history.server; FR-027).
#[test]
fn items_made_on_a_server_show_via() {
    use offlinegloss_core::test_util::llm::{Script, ScriptedRule, ScriptedTurn};
    let explanation = r#"{"lemma":"книга","pos":"noun","pronunciation":null,"meaning_in_context":null,"senses":["book"],"examples":[],"notes":null}"#;
    let script = Script {
        rules: vec![ScriptedRule {
            contains: "книгами".into(),
            seq2seq: false,
            turn: ScriptedTurn::text(&[explanation]),
        }],
        fallback: Some(ScriptedTurn::text(&["我在", "读书。"])),
        ..Script::default()
    };
    let s = common::Served::start(&script, &[]);
    let c = common::client(Some(&s));
    let host = s.host();

    let (code, _, err) = c.run(&["translate", "--to", "zh", "Я читаю книгу."]);
    assert_eq!(code, 0, "{err}");
    let (code, _, err) = c.run(&["explain", "книгами", "--lang", "en"]);
    assert_eq!(code, 0, "{err}");
    // And one made locally on the server machine, for contrast.
    let (code, _, err) = s.env.run(&["translate", "--local", "--to", "zh", "Hello"]);
    assert_eq!(code, 0, "{err}");

    let (code, out, _) = c.run(&["history", "list"]);
    assert_eq!(code, 0);
    let via = format!("via {host}");
    assert_eq!(out.matches(&via).count(), 2, "{out}");

    let (_, v) = c.json(&["history", "list"]);
    let items = v["items"].as_array().unwrap();
    assert_eq!(items.len(), 2, "{v}");
    for i in items {
        assert_eq!(i["server"], host, "{i}");
    }
    let id = items[0]["id"].as_i64().unwrap().to_string();
    let (code, out, _) = c.run(&["history", "show", &id]);
    assert_eq!(code, 0);
    assert!(out.lines().next().unwrap().contains(&via), "{out}");
    let (_, v) = c.json(&["history", "show", &id]);
    assert_eq!(v["server"], host);

    // The server's own history has only its local item, with no server.
    let (_, v) = s.env.json(&["history", "list"]);
    let items = v["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{v}");
    assert_eq!(items[0]["query"], "Hello");
    assert_eq!(items[0]["server"], Value::Null);
    let (code, out, _) = s.env.run(&["history", "list"]);
    assert_eq!(code, 0);
    assert!(!out.contains("via"), "{out}");
}
