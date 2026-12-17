//! Shared harness for the 002 CLI tests: a temp data dir, config file, scripted engine
//! (`OFFLINEGLOSS_TEST_ENGINE`) and helpers to run or spawn the binary. No model, no
//! internet (constitution V).
#![allow(dead_code)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use assert_cmd::Command;
use offlinegloss_core::test_util::TestData;
use offlinegloss_core::test_util::llm::{Script, install_test_model};

pub struct Env {
    pub t: TestData,
    pub config: PathBuf,
    pub script: PathBuf,
    pub extra_env: Vec<(String, String)>,
}

impl Env {
    /// Empty data dir, no dictionaries, no models.
    pub fn new() -> Self {
        Self::from(TestData::new())
    }

    /// Fixture dictionaries (zh-en, ru-en, en).
    pub fn with_dicts() -> Self {
        Self::from(TestData::with_fixtures())
    }

    fn from(t: TestData) -> Self {
        let config = t.dir.path().join("config.toml");
        let script = t.dir.path().join("script.json");
        let env = Self {
            t,
            config,
            script,
            extra_env: Vec::new(),
        };
        env.set_script(&Script::default());
        env
    }

    /// Registers a synthetic model (the first one becomes active).
    pub fn model(&self, id: &str) -> &Self {
        install_test_model(&self.t.paths, &self.config, id);
        self
    }

    /// Registers a synthetic translation-only model (the first one becomes
    /// `translate.model`).
    pub fn translation_model(&self, id: &str) -> &Self {
        offlinegloss_core::test_util::llm::install_test_translation_model(
            &self.t.paths,
            &self.config,
            id,
        );
        self
    }

    pub fn set_script(&self, script: &Script) {
        std::fs::write(&self.script, serde_json::to_string(script).unwrap()).unwrap();
    }

    pub fn config(&self, toml: &str) {
        std::fs::write(&self.config, toml).unwrap();
    }

    fn command(&self) -> std::process::Command {
        let mut c = std::process::Command::new(env!("CARGO_BIN_EXE_offlinegloss"));
        c.arg("--data-dir")
            .arg(self.t.paths.data_dir())
            .args(["--color", "never"])
            .env("OFFLINEGLOSS_CONFIG", &self.config)
            .env("OFFLINEGLOSS_TEST_ENGINE", &self.script)
            .env_remove("OFFLINEGLOSS_DATA_DIR")
            .env_remove("OFFLINEGLOSS_DEBUG_AVAILABLE_MEM")
            .env_remove("OFFLINEGLOSS_DEBUG_TOTAL_MEM")
            .env_remove("OFFLINEGLOSS_DEBUG_MACHINE_CLASS");
        for (k, v) in &self.extra_env {
            c.env(k, v);
        }
        c
    }

    /// Runs to completion with `stdin`; returns (exit code, stdout, stderr).
    pub fn run_with_stdin(&self, args: &[&str], stdin: &str) -> (i32, String, String) {
        let o = Command::from_std(self.command())
            .args(args)
            .write_stdin(stdin.to_owned())
            .output()
            .unwrap();
        (
            o.status.code().unwrap_or(-1),
            String::from_utf8(o.stdout).unwrap(),
            String::from_utf8(o.stderr).unwrap(),
        )
    }

    pub fn run(&self, args: &[&str]) -> (i32, String, String) {
        self.run_with_stdin(args, "")
    }

    pub fn json(&self, args: &[&str]) -> (i32, serde_json::Value) {
        let mut a = vec!["--json"];
        a.extend_from_slice(args);
        let (code, out, err) = self.run(&a);
        let v = serde_json::from_str(&out).unwrap_or_else(|e| panic!("{e}: {out} / {err}"));
        (code, v)
    }

    /// Runs on a pseudo-terminal (stdin, stdout and stderr are a TTY) with `script` from
    /// util-linux, typing `input`; returns (exit code, everything printed).
    #[cfg(target_os = "linux")]
    pub fn run_tty(&self, args: &[&str], input: &str) -> (i32, String) {
        let cmd = self.command();
        let quote =
            |s: &std::ffi::OsStr| format!("'{}'", s.to_string_lossy().replace('\'', "'\\''"));
        let mut line = quote(cmd.get_program());
        for a in cmd.get_args().chain(args.iter().map(std::ffi::OsStr::new)) {
            line.push(' ');
            line.push_str(&quote(a));
        }
        let mut script = std::process::Command::new("script");
        script.args(["-q", "-e", "-c", &line, "/dev/null"]);
        for (k, v) in cmd.get_envs() {
            match v {
                Some(v) => script.env(k, v),
                None => script.env_remove(k),
            };
        }
        let o = Command::from_std(script)
            .write_stdin(input.to_owned())
            .output()
            .unwrap();
        (
            o.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&o.stdout).into_owned(),
        )
    }

    /// Starts the binary with piped stdin/stdout/stderr.
    pub fn spawn(&self, args: &[&str]) -> Child {
        self.command()
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    }
}

/// Sends SIGINT (Ctrl-C) to a child process.
#[cfg(unix)]
pub fn interrupt(child: &Child) {
    let ok = std::process::Command::new("kill")
        .args(["-INT", &child.id().to_string()])
        .status()
        .unwrap()
        .success();
    assert!(ok, "kill -INT failed");
}

/// Reads stdout until `needle` appears (or panics after 10 s).
pub fn read_until(child: &mut Child, needle: &str) -> String {
    let out = child.stdout.as_mut().unwrap();
    let start = std::time::Instant::now();
    let mut seen = Vec::new();
    let mut buf = [0u8; 64];
    while !String::from_utf8_lossy(&seen).contains(needle) {
        assert!(
            start.elapsed().as_secs() < 10,
            "timed out waiting for {needle:?}"
        );
        let n = out.read(&mut buf).unwrap();
        assert!(
            n > 0,
            "stdout closed before {needle:?}: {}",
            String::from_utf8_lossy(&seen)
        );
        seen.extend_from_slice(&buf[..n]);
    }
    String::from_utf8_lossy(&seen).into_owned()
}

/// Waits for exit and returns (code, rest of stdout, stderr).
pub fn finish(mut child: Child) -> (i32, String, String) {
    drop(child.stdin.take());
    let mut out = String::new();
    let mut err = String::new();
    child
        .stdout
        .take()
        .unwrap()
        .read_to_string(&mut out)
        .unwrap();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut err)
        .unwrap();
    let code = child.wait().unwrap().code().unwrap_or(-1);
    (code, out, err)
}

pub fn write_stdin(child: &mut Child, s: &str) {
    let stdin = child.stdin.as_mut().unwrap();
    stdin.write_all(s.as_bytes()).unwrap();
    stdin.flush().unwrap();
}

/// A port nobody listens on now. Another test can take it at any time, so start servers
/// with [`ANY_PORT`] instead.
pub fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// `serve` chooses a free port itself; [`Lines::port`] tells which.
pub const ANY_PORT: &str = "127.0.0.1:0";

/// stderr lines of a running child, read on a thread.
pub struct Lines {
    rx: mpsc::Receiver<String>,
    seen: Vec<String>,
}

impl Lines {
    pub fn of(child: &mut Child) -> Self {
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
    pub fn wait_for(&mut self, needle: &str) -> String {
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

    /// The port of a starting `serve`, from its "Listening on" line.
    pub fn port(&mut self) -> u16 {
        let l = self.wait_for("Listening on http://127.0.0.1:");
        let rest = l.split_once("127.0.0.1:").unwrap().1;
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        digits.parse().unwrap()
    }

    pub fn all(&mut self) -> String {
        while let Ok(l) = self.rx.recv_timeout(Duration::from_secs(5)) {
            self.seen.push(l);
        }
        self.seen.join("\n")
    }
}

pub fn term(child: &Child) {
    let ok = std::process::Command::new("kill")
        .args(["-TERM", &child.id().to_string()])
        .status()
        .unwrap()
        .success();
    assert!(ok);
}

pub fn wait_exit(child: &mut Child, within: Duration) -> i32 {
    let deadline = Instant::now() + within;
    loop {
        if let Some(s) = child.try_wait().unwrap() {
            return s.code().unwrap_or(-1);
        }
        assert!(Instant::now() < deadline, "did not exit within {within:?}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// `offlinegloss serve` on 127.0.0.1:<free port> over its own data dir (fixture
/// dictionaries, model `gen`).
pub struct Served {
    pub env: Env,
    child: Option<Child>,
    pub lines: Lines,
    pub port: u16,
    pub token: String,
}

impl Served {
    pub fn start(script: &Script, extra: &[&str]) -> Self {
        let env = Env::with_dicts();
        env.model("gen");
        env.set_script(script);
        Self::start_in(env, extra)
    }

    pub fn start_in(env: Env, extra: &[&str]) -> Self {
        let (code, token, err) = env.run(&["server", "token"]);
        assert_eq!(code, 0, "{err}");
        let mut args = vec!["serve", "--listen", ANY_PORT];
        args.extend_from_slice(extra);
        let mut child = env.spawn(&args);
        let mut lines = Lines::of(&mut child);
        let port = lines.port();
        Self {
            env,
            child: Some(child),
            lines,
            port,
            token: token.trim().to_owned(),
        }
    }

    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    pub fn host(&self) -> String {
        format!("127.0.0.1:{}", self.port)
    }

    /// Stops the server (SIGTERM) and waits for it.
    pub fn stop(&mut self) {
        if let Some(mut c) = self.child.take() {
            term(&c);
            wait_exit(&mut c, Duration::from_secs(10));
        }
    }
}

impl Drop for Served {
    fn drop(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

/// A client machine: fixture dictionaries, no model; `remote.*` set to `server` when given.
pub fn client(server: Option<&Served>) -> Env {
    let c = Env::with_dicts();
    if let Some(s) = server {
        configure(&c, &s.url(), Some(&s.token));
    }
    c
}

pub fn configure(c: &Env, url: &str, token: Option<&str>) {
    let (code, _, err) = c.run(&["config", "set", "remote.url", url]);
    assert_eq!(code, 0, "{err}");
    if let Some(t) = token {
        let (code, _, err) = c.run(&["config", "set", "--", "remote.token", t]);
        assert_eq!(code, 0, "{err}");
    }
}

/// A raw HTTP/1.1 request; returns (status, body).
pub fn http(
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
