//! 003 T032/T033: `translate`/`explain` on a server and `server check`, against a spawned
//! `offlinegloss serve` with the scripted engine (contracts/cli.md "translate / explain with
//! a server", `server check`; FR-024, FR-025, FR-028; SC-006).

mod common;

use std::time::{Duration, Instant};

use common::{Env, Served, client, configure, finish, free_port, interrupt, read_until};
use offlinegloss_core::settings::Settings;
use offlinegloss_core::test_util::llm::{
    Script, ScriptedRule, ScriptedTurn, WRITE_TEXT, write_rules,
};

const EXPLANATION: &str = r#"{"lemma":"книга","pos":"noun","pronunciation":null,"meaning_in_context":null,"senses":["book"],"examples":[],"notes":null}"#;

fn script() -> Script {
    Script {
        rules: vec![ScriptedRule {
            contains: "книгами".into(),
            seq2seq: false,
            turn: ScriptedTurn::text(&[EXPLANATION]),
        }],
        fallback: Some(ScriptedTurn::text(&["我在", "读书。"])),
        ..Script::default()
    }
}

fn slow_script() -> Script {
    let parts: Vec<&str> = std::iter::repeat_n("字", 300).collect();
    Script {
        fallback: Some(ScriptedTurn::slow(&parts, 20)),
        ..script()
    }
}

/// An address nothing listens on.
fn dead_url() -> String {
    format!("http://127.0.0.1:{}", free_port())
}

#[test]
fn translate_and_explain_on_the_configured_server() {
    let s = Served::start(&script(), &[]);
    let c = client(Some(&s));

    let (code, out, err) = c.run(&["translate", "--to", "zh", "Я читаю книгу."]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "我在读书。\n");
    assert!(
        err.contains(&format!("ru → zh · gen @ {}", s.host())),
        "{err}"
    );
    assert!(
        !err.contains("warning"),
        "loopback is not warned about: {err}"
    );

    let (code, out, err) = c.run(&[
        "explain",
        "книгами",
        "--context",
        "Он пришёл домой с книгами.",
        "--lang",
        "en",
    ]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("книга"), "dictionary entries first: {out}");
    assert!(
        out.contains(&format!("── AI explanation (gen @ {}) ──", s.host())),
        "{out}"
    );
    assert!(out.contains("1. book"), "{out}");
}

#[test]
fn server_and_token_flags_and_json() {
    let s = Served::start(&script(), &[]);
    let c = client(None);
    let url = s.url();
    let flags = ["--server", url.as_str(), "--token", s.token.as_str()];

    let mut args = vec!["translate", "--to", "zh", "Я читаю книгу."];
    args.extend_from_slice(&flags);
    let (code, v) = c.json(&args);
    assert_eq!(code, 0, "{v}");
    assert_eq!(v["text"], "我在读书。");
    assert_eq!(v["server"], s.host());
    assert_eq!(v["model"], "gen");
    assert!(v["notes"].is_array(), "{v}");

    let mut args = vec!["explain", "книгами", "--lang", "en"];
    args.extend_from_slice(&flags);
    let (code, v) = c.json(&args);
    assert_eq!(code, 0, "{v}");
    assert_eq!(v["server"], s.host());
    assert_eq!(v["model"], "gen");
    assert!(v["notes"].is_array(), "{v}");

    // Locally `server` is null.
    let (code, v) = s
        .env
        .json(&["translate", "--local", "--to", "zh", "Я читаю книгу."]);
    assert_eq!(code, 0, "{v}");
    assert_eq!(v["server"], serde_json::Value::Null);
}

#[test]
fn notes_from_the_server() {
    let env = Env::with_dicts();
    env.model("gen");
    env.set_script(&script());
    let mut settings = Settings::load(&env.config).unwrap();
    settings
        .model
        .by_language
        .insert("ru".parse().unwrap(), "missing".into());
    settings.save(&env.config).unwrap();
    let s = Served::start_in(env, &[]);
    let c = client(Some(&s));

    let (code, _, err) = c.run(&["explain", "книгами", "--lang", "en"]);
    assert_eq!(code, 0, "{err}");
    assert!(err.contains("note: model for ru 'missing' is"), "{err}");
    let (code, v) = c.json(&["explain", "книгами", "--lang", "en"]);
    assert_eq!(code, 0);
    assert!(
        v["notes"][0]
            .as_str()
            .unwrap()
            .contains("model for ru 'missing'"),
        "{v}"
    );
}

#[test]
fn local_flag_ignores_the_server() {
    let c = client(None);
    configure(&c, &dead_url(), Some("t"));
    let (code, _, err) = c.run(&["translate", "--local", "--to", "zh", "Я читаю книгу."]);
    assert_eq!(code, 6, "{err}");
    assert!(!err.contains("unreachable"), "{err}");
    assert!(err.contains("needs a language model"), "{err}");
    let (code, _, err) = c.run(&["translate", "--local", "--server", "http://x:1", "hi"]);
    assert_eq!(code, 2, "{err}");
}

#[test]
fn wrong_token_is_exit_2_with_the_hint() {
    let s = Served::start(&script(), &[]);
    let c = client(None);
    configure(&c, &s.url(), Some("wrong"));
    let (code, _, err) = c.run(&["translate", "--to", "zh", "Я читаю книгу."]);
    assert_eq!(code, 2, "{err}");
    assert!(
        err.contains(
            "the server refused the token: run `offlinegloss server token` on the server and \
             set it with `offlinegloss config set remote.token <TOKEN>`"
        ),
        "{err}"
    );
}

#[test]
fn stopped_server_is_exit_6_within_5_seconds_with_local_entries() {
    let mut s = Served::start(&script(), &[]);
    let c = client(Some(&s));
    s.stop();

    let started = Instant::now();
    let (code, out, err) = c.run(&["translate", "--to", "zh", "Я читаю книгу."]);
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(code, 6, "{err}");
    assert_eq!(out, "");
    assert!(
        err.contains(&format!(
            "error: server {} is unreachable; translating needs the server or a local model \
             (use --local)",
            s.url()
        )),
        "{err}"
    );

    let started = Instant::now();
    let (code, out, err) = c.run(&["explain", "книгами"]);
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(code, 6, "{err}");
    assert!(out.contains("книга"), "local dictionary entries: {out}");
    assert!(err.contains("is unreachable; explaining needs"), "{err}");

    let (code, v) = c.json(&["translate", "--to", "zh", "Я читаю книгу."]);
    assert_eq!(code, 6);
    assert_eq!(v["error"]["code"], "engine_unavailable");

    // Lookup and suggest stay local (FR-025).
    let (code, out, err) = c.run(&["lookup", "книгами"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("книга"), "{out}");
    let (code, v) = c.json(&["suggest", "кни"]);
    assert_eq!(code, 0, "{v}");
    assert!(!v["suggestions"].as_array().unwrap().is_empty(), "{v}");
}

#[test]
fn busy_is_exit_6() {
    let s = Served::start(&slow_script(), &["--queue-wait", "0"]);
    let c = client(Some(&s));
    let mut first = c.spawn(&["translate", "--to", "zh", "Я читаю книгу."]);
    read_until(&mut first, "字");
    let (code, _, err) = c.run(&["translate", "--to", "zh", "Я читаю книгу."]);
    assert_eq!(code, 6, "{err}");
    assert!(
        err.contains("error: the server is busy; try again in 5 seconds"),
        "{err}"
    );
    let _ = first.kill();
    let _ = first.wait();
}

#[test]
fn local_only_flags_are_refused_with_a_server() {
    let c = client(None);
    let url = dead_url();
    for flag in [&["--force-load"][..], &["--threads", "2"][..]] {
        let mut args = vec!["translate", "--server", url.as_str(), "--to", "zh", "hi"];
        args.extend_from_slice(flag);
        let (code, _, err) = c.run(&args);
        assert_eq!(code, 2, "{flag:?}: {err}");
        assert!(err.contains("--local"), "{err}");
    }
    // Also with the server from the settings.
    configure(&c, &url, None);
    let (code, _, err) = c.run(&["explain", "книга", "--force-load"]);
    assert_eq!(code, 2, "{err}");
    let (code, _, err) = c.run(&["translate", "--token", "x", "--local", "hi"]);
    assert_eq!(code, 2, "{err}");
}

#[test]
fn plain_http_to_another_machine_is_warned_about_once() {
    let c = client(None);
    // TEST-NET-1: never routed, so this also shows the 3 s connect limit.
    let started = Instant::now();
    let (code, _, err) = c.run(&[
        "translate",
        "--server",
        "http://192.0.2.1:7737",
        "--to",
        "zh",
        "Я читаю книгу.",
    ]);
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(code, 6, "{err}");
    let warning = "warning: the connection to 192.0.2.1 is not encrypted; the token and your \
                   text can be read on the network (see docs/server.md)";
    assert_eq!(err.matches(warning).count(), 1, "{err}");
}

#[cfg(unix)]
#[test]
fn ctrl_c_is_exit_130_and_the_server_stops() {
    let mut s = Served::start(&slow_script(), &[]);
    let c = client(Some(&s));
    let mut child = c.spawn(&["translate", "--to", "zh", "Я читаю книгу."]);
    read_until(&mut child, "字");
    interrupt(&child);
    let started = Instant::now();
    let (code, out, err) = finish(child);
    assert_eq!(code, 130, "{err}");
    assert!(started.elapsed() < Duration::from_secs(2));
    assert!(err.contains("[cancelled]"), "{err}");
    assert!(out.chars().filter(|&c| c == '字').count() < 300);
    s.lines.wait_for("translate 499");
    s.stop();
}

#[test]
fn interactive_session_uses_the_server() {
    let s = Served::start(&script(), &[]);
    let c = client(Some(&s));
    let (code, out, err) = c.run_with_stdin(
        &["translate", "-i", "--to", "zh"],
        "Я читаю книгу.\n:unload\n",
    );
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "我在读书。\n");
    assert!(err.contains(&format!("@ {}", s.host())), "{err}");
    assert!(
        err.contains(":unload works only with this machine's models"),
        "{err}"
    );
}

// ---- T033: server check

#[test]
fn server_check_reachable_and_accepted() {
    let s = Served::start(&script(), &[]);
    let c = client(Some(&s));
    let (code, out, err) = c.run(&["server", "check"]);
    assert_eq!(code, 0, "{err}");
    let version = env!("CARGO_PKG_VERSION");
    assert!(
        out.contains(&format!(
            "Server:       {} (OfflineGloss {version}, API v1)",
            s.url()
        )),
        "{out}"
    );
    assert!(out.contains("Token:        accepted"), "{out}");
    assert!(out.contains("Engine:       local"), "{out}");
    assert!(
        out.contains("Models:       gen (explain, translate)"),
        "{out}"
    );
    assert!(out.contains("Dictionaries: test-"), "{out}");
    assert!(
        out.contains("Operations:   lookup, suggest, translate, explain"),
        "{out}"
    );

    // URL and token as arguments.
    let other = client(None);
    let url = s.url();
    let (code, v) = other.json(&["server", "check", &url, "--token", &s.token]);
    assert_eq!(code, 0, "{v}");
    assert_eq!(v["url"], url);
    assert_eq!(v["reachable"], true);
    assert_eq!(v["token_accepted"], true);
    assert_eq!(v["api_version"], 1);
    assert_eq!(v["server_version"], version);
    assert_eq!(v["engine"]["kind"], "local");
    assert!(v["models"].is_array() && v["dictionaries"].is_array());
    assert_eq!(v["operations"][2], "translate");
}

#[test]
fn server_check_unreachable_and_wrong_token() {
    let s = Served::start(&script(), &[]);
    let c = client(None);
    let url = dead_url();
    let (code, _, err) = c.run(&["server", "check", &url]);
    assert_eq!(code, 3, "{err}");
    assert!(
        err.contains(&format!("error: server {url} is unreachable: ")),
        "{err}"
    );
    let (code, v) = c.json(&["server", "check", &url]);
    assert_eq!(code, 3);
    assert_eq!(v["error"]["code"], "network");

    let (code, _, err) = c.run(&["server", "check", &s.url(), "--token", "wrong"]);
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("the server refused the token"), "{err}");

    let (code, _, err) = c.run(&["server", "check"]);
    assert_eq!(code, 2, "no server configured: {err}");
}

// ------------------------------------------------------------------ 008 T057: write

fn write_script() -> Script {
    Script {
        rules: write_rules(),
        ..script()
    }
}

#[test]
fn only_the_model_part_uses_the_server() {
    let mut s = Served::start(&write_script(), &[]);
    let c = client(Some(&s));
    // This machine's settings count, whatever the server's are.
    for (key, value) in [("write.off", "grammar"), ("write.audience", "manager")] {
        assert_eq!(c.run(&["config", "set", key, value]).0, 0);
    }
    let (_, plain) = c.json(&["write", "check", WRITE_TEXT]);
    let (code, out, err) = c.run(&["write", "check", WRITE_TEXT, "--ai"]);
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains(&format!("── AI check (gen @ {}) ──", s.host())),
        "{out}"
    );
    assert!(
        out.contains("missing part") && out.contains("off: grammar"),
        "{out}"
    );
    assert!(
        !out.contains("She has waited"),
        "grammar is off here: {out}"
    );
    s.lines.wait_for("write_check 200");

    let (code, v) = c.json(&["write", "check", WRITE_TEXT, "--ai"]);
    assert_eq!(code, 0, "{v}");
    assert_eq!(v["audience"], "manager");
    assert_eq!(v["model"]["id"], "gen");
    let rules = plain["findings"].as_array().unwrap();
    let all = v["findings"].as_array().unwrap();
    assert_eq!(&all[..rules.len()], &rules[..], "the local rule findings");
    assert!(all[rules.len()..].iter().all(|f| f["origin"] == "model"));
    assert!(all.iter().all(|f| f["category"] != "grammar"));

    let (code, out, err) = c.run(&["write", "wordings", WRITE_TEXT, "--quote", "utilize"]);
    assert_eq!(
        (code, out.as_str()),
        (0, "We use the new contract.\n"),
        "{err}"
    );
    s.lines.wait_for("write_wordings 200");
}

/// 011: chosen paragraphs and an Org file are checked by the server's model.
#[test]
fn chosen_paragraphs_on_the_server() {
    let mut s = Served::start(&write_script(), &[]);
    let c = client(Some(&s));
    let text = format!("We left early.\n\n{WRITE_TEXT}");
    let args = [
        "write",
        "check",
        &text,
        "--ai",
        "--paragraph",
        "1",
        "--format",
        "org",
    ];
    let (code, v) = c.json(&args);
    assert_eq!(code, 0, "{v}");
    assert_eq!(v["model"]["error"], serde_json::Value::Null, "{v}");
    let findings = v["findings"].as_array().unwrap();
    assert!(findings.iter().all(|f| f["paragraph"] == 1), "{v}");
    s.lines.wait_for("write_check 200");
}

/// FR-032: without `--ai` nothing connects to the configured server.
#[test]
fn rules_do_not_contact_the_server() {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    l.set_nonblocking(true).unwrap();
    let c = client(None);
    configure(
        &c,
        &format!("http://{}", l.local_addr().unwrap()),
        Some("t"),
    );
    let (code, out, _) = c.run(&["write", "check", WRITE_TEXT]);
    assert_eq!(code, 0);
    assert!(out.contains("utilize"));
    // 011: nor do the `text` commands, which are instant here.
    for cmd in ["structure", "repair", "breaks"] {
        assert_eq!(c.run(&["text", cmd, WRITE_TEXT]).0, 0, "{cmd}");
    }
    assert_eq!(
        l.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

/// FR-036: the findings of the rules stay, and the message says what to do.
#[test]
fn a_missing_server_keeps_the_rule_findings() {
    let c = client(None);
    configure(&c, &dead_url(), Some("t"));
    let (code, out, err) = c.run(&["write", "check", WRITE_TEXT, "--ai"]);
    assert_eq!(code, 6, "{err}");
    assert!(out.contains("utilize"), "{out}");
    let want = "is unreachable; the AI check needs the server or a local model (use --local)";
    assert!(err.contains(want), "{err}");
    let (code, v) = c.json(&["write", "check", WRITE_TEXT, "--ai"]);
    assert_eq!(code, 6);
    assert_eq!(v["model"]["error"]["code"], "engine_unavailable");
    assert!(!v["findings"].as_array().unwrap().is_empty());
}

/// SC-008: the same rule findings from the CLI, the API and the MCP tool's source for every
/// evaluation text (the tool equals the API: `mcp_http.rs`).
#[test]
fn cli_and_api_find_the_same() {
    let s = Served::start(&write_script(), &[]);
    let texts = offlinegloss_core::write::eval::eval_set().texts;
    assert!(texts.len() >= 40);
    for t in texts {
        let (code, cli) = s
            .env
            .json(&["write", "check", &t.text, "--intent", t.intent.as_str()]);
        assert_eq!(code, 0, "{}", t.id);
        let body = serde_json::json!({"text": t.text, "intent": t.intent}).to_string();
        let path = "/v1/write/check";
        let (status, api) = common::http(s.port, "POST", path, Some(&s.token), Some(&body));
        assert_eq!(status, 200, "{}: {api}", t.id);
        let api: serde_json::Value = serde_json::from_str(&api).unwrap();
        assert_eq!(cli["findings"], api["findings"], "{}", t.id);
    }
}

// ------------------------------------------------------------------ 009 T049: phrase

const SENTENCE: &str = "We discussed the issue.";
const REPLACEMENTS: &str =
    r#"{"results":[{"text":"matter","register":"neutral","sentence":"We discussed the matter."}]}"#;

fn phrase_script() -> Script {
    let mut s = script();
    s.rules.insert(
        0,
        ScriptedRule {
            contains: SENTENCE.into(),
            seq2seq: false,
            turn: ScriptedTurn::text(&[REPLACEMENTS]),
        },
    );
    s
}

/// FR-021: synonyms from this machine's thesaurus, replacements from the server's model.
#[test]
fn phrase_asks_the_server_only_for_the_model_part() {
    // The server has no thesaurus; this machine has.
    let mut s = Served::start(&phrase_script(), &[]);
    let c = client(Some(&s));
    offlinegloss_core::test_util::install_phrase_fixtures(&c.t.paths).unwrap();
    let (code, out, err) = c.run(&["phrase", "issue", "--in", SENTENCE, "--ai"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("SYNONYMS"), "{out}");
    assert!(out.contains("REPLACEMENTS (AI)"), "{out}");
    assert!(out.contains("We discussed the matter."), "{out}");
    assert!(err.contains(&format!("Asking gen @ {}", s.host())), "{err}");
    s.lines.wait_for("phrase 200");

    let (code, v) = c.json(&["phrase", "issue", "--in", SENTENCE, "--ai"]);
    assert_eq!(code, 0, "{v}");
    assert_eq!(v["groups"][0]["kind"], "synonym");
    assert_eq!(v["model"]["id"], "gen");
    let last = v["groups"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(last["results"][0]["source"], "model");

    // Without --ai nothing goes to the server, and --local uses no server.
    let (code, _, err) = c.run(&["phrase", "issue", "--ai", "--local", "--kind", "idiom"]);
    assert_ne!(code, 0);
    assert!(err.contains("model"), "{err}");
}

/// FR-021: an unreachable server keeps the offline results, and says what to do.
#[test]
fn a_missing_server_keeps_the_offline_phrases() {
    let c = client(None);
    offlinegloss_core::test_util::install_phrase_fixtures(&c.t.paths).unwrap();
    configure(&c, &dead_url(), Some("t"));
    let (code, out, err) = c.run(&["phrase", "issue", "--ai"]);
    assert_eq!(code, 6, "{err}");
    assert!(out.contains("SYNONYMS"), "{out}");
    let want = "is unreachable; phrase search with the model needs the server or a local model (use --local)";
    assert!(err.contains(want), "{err}");
    let (code, v) = c.json(&["phrase", "issue", "--ai"]);
    assert_eq!(code, 6);
    assert_eq!(v["model"]["error"]["code"], "engine_unavailable");
    assert_eq!(v["groups"][0]["kind"], "synonym");
}
