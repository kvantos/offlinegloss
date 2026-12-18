//! A fake Ollama for tests (003 T047, research R13): `POST /api/chat` streams scripted NDJSON
//! as Ollama does, `GET /api/tags` lists the models it "has"; every chat request body is
//! recorded, and streams the client closed before their end are counted. Runs on its own
//! thread and runtime, so sync and async tests can use it; stops when dropped.
//!
//! Also used by `crates/remote/tests/contract.rs` and the CLI tests (`#[path]`).

#![allow(dead_code)]

use std::convert::Infallible;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Json;
use axum::body::Body;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use serde_json::{Value, json};

/// What the fake answers to one chat request.
#[derive(Debug, Clone)]
pub enum Reply {
    /// Content parts `delay_ms` apart, then the `done` line with `done_reason`.
    Parts {
        parts: Vec<String>,
        delay_ms: u64,
        done_reason: String,
        /// `prompt_eval_count` of the `done` line, when set.
        prompt_eval_count: Option<u64>,
    },
    /// An HTTP error with Ollama's `{"error": …}` body.
    Status(u16, String),
    /// `parts`, then an `{"error": …}` line in the stream (HTTP 200).
    FailAfter(Vec<String>, String),
}

impl Reply {
    pub fn text(parts: &[&str]) -> Self {
        Self::slow(parts, 0)
    }

    pub fn slow(parts: &[&str], delay_ms: u64) -> Self {
        Reply::Parts {
            parts: parts.iter().map(|p| (*p).to_owned()).collect(),
            delay_ms,
            done_reason: "stop".into(),
            prompt_eval_count: None,
        }
    }

    /// `parts`, then `done` with `done_reason` and `prompt_eval_count`.
    pub fn ended(parts: &[&str], done_reason: &str, prompt_eval_count: Option<u64>) -> Self {
        Reply::Parts {
            parts: parts.iter().map(|p| (*p).to_owned()).collect(),
            delay_ms: 0,
            done_reason: done_reason.into(),
            prompt_eval_count,
        }
    }
}

struct State {
    models: Vec<String>,
    rules: Vec<(String, Reply)>,
    fallback: Reply,
    requests: Mutex<Vec<Value>>,
    closed_early: AtomicUsize,
}

pub struct FakeOllama {
    pub url: String,
    state: Arc<State>,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl FakeOllama {
    /// A fake that has `models`; a chat request whose last user or system message contains
    /// a rule's text gets that rule's reply, any other the `fallback`.
    pub fn start(models: &[&str], rules: Vec<(&str, Reply)>, fallback: Reply) -> Self {
        let state = Arc::new(State {
            models: models.iter().map(|m| (*m).to_owned()).collect(),
            rules: rules.into_iter().map(|(k, r)| (k.to_owned(), r)).collect(),
            fallback,
            requests: Mutex::default(),
            closed_early: AtomicUsize::new(0),
        });
        let app = axum::Router::new()
            .route("/api/chat", post(chat))
            .route("/api/tags", get(tags))
            .with_state(state.clone());
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let (stop, stop_rx) = tokio::sync::oneshot::channel::<()>();
        let thread = std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .unwrap();
            rt.block_on(async move {
                let l = tokio::net::TcpListener::from_std(listener).unwrap();
                let _ = axum::serve(l, app)
                    .with_graceful_shutdown(async {
                        let _ = stop_rx.await;
                    })
                    .await;
            });
            rt.shutdown_timeout(Duration::from_millis(100));
        });
        Self {
            url: format!("http://{addr}"),
            state,
            stop: Some(stop),
            thread: Some(thread),
        }
    }

    /// The chat request bodies received, in order.
    pub fn requests(&self) -> Vec<Value> {
        self.state.requests.lock().unwrap().clone()
    }

    /// Streams whose client went away before the `done` line.
    pub fn closed_early(&self) -> usize {
        self.state.closed_early.load(Ordering::SeqCst)
    }
}

impl Drop for FakeOllama {
    fn drop(&mut self) {
        if let Some(s) = self.stop.take() {
            let _ = s.send(());
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// The URL of an Ollama that is not running: a free port nobody listens on.
pub fn down_url() -> String {
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    format!("http://127.0.0.1:{port}")
}

async fn tags(axum::extract::State(s): axum::extract::State<Arc<State>>) -> Json<Value> {
    let models: Vec<Value> = s
        .models
        .iter()
        .map(|m| json!({ "name": m, "model": m, "size": 1 }))
        .collect();
    Json(json!({ "models": models }))
}

fn line(v: Value) -> Result<String, Infallible> {
    Ok(format!("{v}\n"))
}

async fn chat(
    axum::extract::State(s): axum::extract::State<Arc<State>>,
    Json(body): Json<Value>,
) -> Response {
    s.requests.lock().unwrap().push(body.clone());
    let model = body["model"].as_str().unwrap_or_default().to_owned();
    if !s.models.contains(&model) {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("model \"{model}\" not found, try pulling it first") })),
        )
            .into_response();
    }
    let last = |role: &str| {
        body["messages"]
            .as_array()
            .and_then(|m| m.iter().rev().find(|m| m["role"] == role))
            .and_then(|m| m["content"].as_str())
            .unwrap_or_default()
            .to_owned()
    };
    let (last_user, system) = (last("user"), last("system"));
    let reply = s
        .rules
        .iter()
        .find(|(k, _)| last_user.contains(k.as_str()) || system.contains(k.as_str()))
        .map(|(_, r)| r.clone())
        .unwrap_or_else(|| s.fallback.clone());
    let (parts, delay_ms, end) = match reply {
        Reply::Status(code, msg) => {
            return (
                StatusCode::from_u16(code).unwrap(),
                Json(json!({ "error": msg })),
            )
                .into_response();
        }
        Reply::Parts {
            parts,
            delay_ms,
            done_reason,
            prompt_eval_count,
        } => (parts, delay_ms, Ok((done_reason, prompt_eval_count))),
        Reply::FailAfter(parts, msg) => (parts, 0, Err(msg)),
    };
    let (tx, rx) = tokio::sync::mpsc::channel::<Result<String, Infallible>>(1);
    let state = s.clone();
    tokio::spawn(async move {
        let msg = |content: &str, done: bool| {
            json!({
                "model": model, "created_at": "2026-12-15T10:00:00Z",
                "message": { "role": "assistant", "content": content }, "done": done
            })
        };
        let n = parts.len();
        for p in parts {
            if delay_ms > 0 {
                tokio::time::sleep(Duration::from_millis(delay_ms)).await;
            }
            if tx.send(line(msg(&p, false))).await.is_err() {
                state.closed_early.fetch_add(1, Ordering::SeqCst);
                return;
            }
        }
        let last = match end {
            Ok((reason, read)) => {
                let mut done = msg("", true);
                done["done_reason"] = json!(reason);
                done["eval_count"] = json!(n);
                if let Some(read) = read {
                    done["prompt_eval_count"] = json!(read);
                }
                done
            }
            Err(e) => json!({ "error": e }),
        };
        let _ = tx.send(line(last)).await;
    });
    let stream = futures_util::stream::unfold(rx, |mut rx| async move {
        rx.recv().await.map(|item| (item, rx))
    });
    Response::builder()
        .header("content-type", "application/x-ndjson")
        .body(Body::from_stream(stream))
        .unwrap()
}

/// The URL of an Ollama that accepts connections and closes them without an answer, as one
/// killed while loading a model does.
pub fn hangup_url() -> String {
    use std::io::Read;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut conn in listener.incoming().flatten() {
            let mut buf = [0u8; 65536];
            let _ = conn.read(&mut buf);
        }
    });
    url
}
