//! Output to a reader that has gone away (`offlinegloss … | head`, `… 2>&1 | head`): the
//! command ends with its normal exit code instead of a panic (exit 101).

mod common;

use std::io::Read;
use std::time::Duration;

use common::{Env, free_port, http, term, wait_exit};

/// Runs `args` with stderr (and with `close_stdout` also stdout) closed by the reader right
/// away; returns the exit code and what stdout got.
fn run_closed(e: &Env, args: &[&str], close_stdout: bool) -> (i32, String) {
    let mut child = e.spawn(args);
    drop(child.stdin.take());
    drop(child.stderr.take());
    let mut out = String::new();
    if close_stdout {
        drop(child.stdout.take());
    } else {
        child
            .stdout
            .take()
            .unwrap()
            .read_to_string(&mut out)
            .unwrap();
    }
    (wait_exit(&mut child, Duration::from_secs(20)), out)
}

#[test]
fn an_error_on_a_closed_stderr_keeps_its_exit_code() {
    let e = Env::with_dicts();
    // No model: the error goes to stderr only.
    let (code, _) = run_closed(&e, &["translate", "--to", "zh", "Я читаю книгу."], false);
    assert_eq!(code, 6);
    let (code, _) = run_closed(&e, &["config", "get", "no.such.key"], false);
    assert_eq!(code, 2);
}

#[test]
fn stdout_still_complete_when_only_stderr_is_closed() {
    let e = Env::with_dicts();
    let port = free_port();
    let url = format!("http://127.0.0.1:{port}");
    // Server unreachable: the local entries on stdout, the message on stderr.
    let (code, out) = run_closed(&e, &["explain", "книгами", "--server", &url], false);
    assert_eq!(code, 6);
    assert!(out.contains("книга"), "{out}");
}

#[test]
fn a_closed_stdout_ends_quietly() {
    let e = Env::with_dicts();
    let (code, _) = run_closed(&e, &["lookup", "книгами"], true);
    assert_eq!(code, 0);
}

#[test]
fn serve_keeps_serving_with_a_closed_stderr() {
    let e = Env::with_dicts();
    let start = || {
        let port = free_port();
        let listen = format!("127.0.0.1:{port}");
        let mut child = e.spawn(&["serve", "--listen", &listen, "--no-auth"]);
        drop(child.stderr.take());
        (port, child)
    };
    let (mut port, mut child) = start();
    let mut tries = 1;
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    // The banner and each request's log line go to the closed stderr.
    loop {
        // Another test can take the port first; nobody sees the message about it here.
        if let Some(status) = child.try_wait().unwrap() {
            assert!(tries < 5, "serve exited: {status:?}");
            tries += 1;
            (port, child) = start();
        }
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok()
            && child.try_wait().unwrap().is_none()
        {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "serve did not start");
        std::thread::sleep(Duration::from_millis(50));
    }
    for _ in 0..3 {
        let (status, body) = http(port, "GET", "/v1/health", None, None);
        assert_eq!(status, 200, "{body}");
    }
    term(&child);
    assert_eq!(wait_exit(&mut child, Duration::from_secs(5)), 0);
}
