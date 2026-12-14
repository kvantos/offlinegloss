//! 003 T027/T028: `offlinegloss serve` and `offlinegloss server token` as a process
//! (contracts/cli.md `serve`, `server token`; research R6, R7, R14; FR-009).

mod common;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::Child;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use common::Env;
use offlinegloss_core::test_util::llm::{Script, ScriptedTurn};

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// stderr lines of a running child, read on a thread.
struct Lines {
    rx: mpsc::Receiver<String>,
    seen: Vec<String>,
}

impl Lines {
    fn of(child: &mut Child) -> Self {
        let err = child.stderr.take().unwrap();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(err).lines() {
                if tx.send(line.unwrap()).is_err() {
                    break;
                }
            }
        });
        Self {
            rx,
            seen: Vec::new(),
        }
    }

    /// Waits up to 10 s for a line containing `needle`.
    fn wait_for(&mut self, needle: &str) -> String {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(l) = self.seen.iter().find(|l| l.contains(needle)) {
                return l.clone();
            }
            let left = deadline.saturating_duration_since(Instant::now());
            match self.rx.recv_timeout(left) {
                Ok(l) => self.seen.push(l),
                Err(_) => panic!("no line with {needle:?} in {:#?}", self.seen),
            }
        }
    }

    fn all(&mut self) -> String {
        while let Ok(l) = self.rx.recv_timeout(Duration::from_secs(5)) {
            self.seen.push(l);
        }
        self.seen.join("\n")
    }
}

/// A raw HTTP/1.1 request; returns (status, body).
fn http(
    port: u16,
    method: &str,
    path: &str,
    token: Option<&str>,
    body: Option<&str>,
) -> (u16, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let mut req =
        format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n");
    if let Some(t) = token {
        req.push_str(&format!("Authorization: Bearer {t}\r\n"));
    }
    if let Some(b) = body {
        req.push_str(&format!(
            "Content-Type: application/json\r\nContent-Length: {}\r\n",
            b.len()
        ));
    }
    req.push_str("\r\n");
    req.push_str(body.unwrap_or(""));
    s.write_all(req.as_bytes()).unwrap();
    let mut res = String::new();
    s.read_to_string(&mut res).unwrap();
    let status = res[9..12].parse().unwrap();
    let body = res.split_once("\r\n\r\n").map_or("", |(_, b)| b).to_owned();
    (status, body)
}

fn term(child: &Child) {
    let ok = std::process::Command::new("kill")
        .args(["-TERM", &child.id().to_string()])
        .status()
        .unwrap()
        .success();
    assert!(ok);
}

fn wait_exit(child: &mut Child, within: Duration) -> i32 {
    let deadline = Instant::now() + within;
    loop {
        if let Some(s) = child.try_wait().unwrap() {
            return s.code().unwrap_or(-1);
        }
        assert!(Instant::now() < deadline, "did not exit within {within:?}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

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
