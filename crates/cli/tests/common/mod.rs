//! Shared harness for the 002 CLI tests: a temp data dir, config file, scripted engine
//! (`OFFLINEGLOSS_TEST_ENGINE`) and helpers to run or spawn the binary. No model, no
//! internet (constitution V).
#![allow(dead_code)]

use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Child, Stdio};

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
