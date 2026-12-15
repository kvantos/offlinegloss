//! 003 T027/T028: `offlinegloss serve` and `offlinegloss server token` as a process
//! (contracts/cli.md `serve`, `server token`; research R6, R7, R14; FR-009).

mod common;
#[path = "../../server/tests/common/fake_ollama.rs"]
mod fake_ollama;

use std::net::TcpListener;
use std::time::Duration;

use common::{Env, Lines, free_port, http, term, wait_exit};
use offlinegloss_core::test_util::llm::{Script, ScriptedTurn};

#[test]
fn server_token_is_created_reused_and_replaced() {
    let e = Env::new();
    let (code, first, err) = e.run(&["server", "token"]);
    assert_eq!(code, 0, "{err}");
    let first = first.trim().to_owned();
    assert_eq!(first.len(), 43);
    assert_eq!(err, "");
    let (_, again, _) = e.run(&["server", "token"]);
    assert_eq!(again.trim(), first);
    let (code, new, err) = e.run(&["server", "token", "--new"]);
    assert_eq!(code, 0);
    assert_ne!(new.trim(), first);
    assert!(
        err.contains("Restart running servers to use the new token."),
        "{err}"
    );
    let (_, v) = e.json(&["server", "token"]);
    assert_eq!(v["token"], new.trim());
}

#[test]
fn serve_answers_logs_and_stops_on_sigterm() {
    let e = Env::with_dicts();
    e.model("tiny");
    e.set_script(&Script {
        fallback: Some(ScriptedTurn::text(&["我在", "读书。"])),
        ..Script::default()
    });
    let port = free_port();
    let listen = format!("127.0.0.1:{port}");
    let mut child = e.spawn(&["serve", "--listen", &listen]);
    let mut lines = Lines::of(&mut child);
    let l = lines.wait_for("Listening on");
    assert_eq!(
        l,
        format!(
            "Listening on http://{listen} (this machine only; use --listen 0.0.0.0:{port} for the home network)"
        )
    );
    lines.wait_for("Engine: local · translation: tiny · explanations: tiny");
    lines.wait_for("Dictionaries: test-zh-en, test-ru-en, test-en");
    lines.wait_for("Token: run `offlinegloss server token` to show it");

    let (_, token, _) = e.run(&["server", "token"]);
    let token = token.trim();
    let (status, body) = http(port, "GET", "/v1/health", None, None);
    assert_eq!(status, 200, "{body}");
    assert_eq!(http(port, "GET", "/v1/info", None, None).0, 401);
    let (status, body) = http(
        port,
        "POST",
        "/v1/translate",
        Some(token),
        Some(r#"{"text":"Я читаю книгу.","to":"zh"}"#),
    );
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("我在读书。"), "{body}");
    lines.wait_for(" translate 200 ");

    term(&child);
    assert_eq!(wait_exit(&mut child, Duration::from_secs(5)), 0);
    let all = lines.all();
    assert!(all.contains("Server stopped."), "{all}");
    assert!(!all.contains("книг"), "no request text in the log: {all}");
}

#[test]
fn serve_without_a_model_says_so() {
    let e = Env::with_dicts();
    let port = free_port();
    let mut child = e.spawn(&[
        "serve",
        "--listen",
        &format!("127.0.0.1:{port}"),
        "--no-auth",
    ]);
    let mut lines = Lines::of(&mut child);
    lines.wait_for("Engine: local");
    lines.wait_for("note: no model installed; translate and explain will answer \"model_needed\"");
    lines.wait_for("Token: none");
    // --no-auth: no token needed from this machine.
    let (status, body) = http(port, "GET", "/v1/info", None, None);
    assert_eq!(status, 200, "{body}");
    let (status, body) = http(
        port,
        "POST",
        "/v1/translate",
        None,
        Some(r#"{"text":"Я читаю книгу.","to":"zh"}"#),
    );
    assert_eq!(status, 503);
    assert!(body.contains("model_needed"), "{body}");
    term(&child);
    assert_eq!(wait_exit(&mut child, Duration::from_secs(5)), 0);
}

#[test]
fn port_in_use_is_exit_4() {
    let e = Env::with_dicts();
    let taken = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = taken.local_addr().unwrap().to_string();
    let (code, _, err) = e.run(&["serve", "--listen", &addr]);
    assert_eq!(code, 4, "{err}");
    assert!(
        err.contains(&format!("error: cannot listen on {addr}: address in use")),
        "{err}"
    );
}

#[test]
fn no_auth_on_a_network_address_is_refused() {
    let e = Env::with_dicts();
    let (code, _, err) = e.run(&["serve", "--listen", "0.0.0.0:7737", "--no-auth"]);
    assert_eq!(code, 2, "{err}");
    assert!(
        err.contains("--no-auth") && err.contains("0.0.0.0:7737"),
        "{err}"
    );
    let (code, _, err) = e.run(&["serve", "--listen", "nonsense"]);
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("'nonsense'"), "{err}");
    let (code, _, err) = e.run(&["serve", "--queue-wait", "301"]);
    assert_eq!(code, 2, "{err}");
}

/// 003 T050: Ollama as the engine, flags over `server.*` settings.
#[test]
fn serve_with_ollama() {
    let ollama = fake_ollama::FakeOllama::start(
        &["gen", "tr"],
        vec![],
        fake_ollama::Reply::text(&["我在", "读书。"]),
    );
    let mut s = common::Served::start_in(
        Env::with_dicts(),
        &[
            "--engine",
            "ollama",
            "--ollama-url",
            &ollama.url,
            "--ollama-model",
            "gen",
            "--ollama-translate-model",
            "tr",
        ],
    );
    s.lines.wait_for(&format!(
        "Engine: ollama ({}) · translation: tr · explanations: gen",
        ollama.url
    ));
    let (code, out, err) = s.env.run(&[
        "translate",
        "--server",
        &s.url(),
        "--token",
        &s.token,
        "--to",
        "zh",
        "Я читаю книгу.",
    ]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out.trim(), "我在读书。");
    assert_eq!(ollama.requests()[0]["model"], "tr");
    let (code, out, err) = s
        .env
        .run(&["server", "check", &s.url(), "--token", &s.token]);
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains(&format!("Engine:       ollama ({})", ollama.url)),
        "{out}"
    );
    s.stop();
}

#[test]
fn serve_with_ollama_not_running_warns_and_answers_engine_unavailable() {
    let url = fake_ollama::down_url();
    let e = Env::with_dicts();
    e.run(&["config", "set", "server.engine", "ollama"]);
    e.run(&["config", "set", "server.ollama_url", &url]);
    e.run(&["config", "set", "server.ollama_model", "qwen3:8b"]);
    let mut s = common::Served::start_in(e, &[]);
    s.lines
        .wait_for(&format!("warning: Ollama at {url} is not reachable"));
    let (code, _, err) = s.env.run(&[
        "translate",
        "--server",
        &s.url(),
        "--token",
        &s.token,
        "--to",
        "zh",
        "Я читаю книгу.",
    ]);
    assert_eq!(code, 6, "{err}");
    assert!(err.contains("not reachable"), "{err}");
    // Dictionaries do not need Ollama.
    let (status, body) = http(
        s.port,
        "GET",
        "/v1/dict/lookup?q=%D0%BA%D0%BD%D0%B8%D0%B3%D0%B0%D0%BC%D0%B8",
        Some(&s.token),
        None,
    );
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("книга"), "{body}");
    s.stop();
}

#[test]
fn ollama_flags_are_checked() {
    let e = Env::with_dicts();
    let (code, _, err) = e.run(&["serve", "--engine", "ollama"]);
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("--ollama-model"), "{err}");
    let (code, _, err) = e.run(&["serve", "--ollama-model", "gen"]);
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("need --engine ollama"), "{err}");
    let (code, _, err) = e.run(&[
        "serve",
        "--engine",
        "ollama",
        "--ollama-model",
        "gen",
        "--ollama-url",
        "localhost:11434",
    ]);
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("--ollama-url"), "{err}");
    let (code, _, err) = e.run(&["serve", "--engine", "llamafile"]);
    assert_eq!(code, 2, "{err}");
}
