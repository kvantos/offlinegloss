//! Shared helpers of the server tests: a data dir with fixture dictionaries and one
//! scripted model, the router, requests and SSE parsing.

#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Request, StatusCode, header};
use http_body_util::BodyExt;
use offlinegloss_core::backend::{Backend, LocalBackend, LocalOptions};
use offlinegloss_core::llm::catalog::ModelCatalog;
use offlinegloss_core::settings::Settings;
use offlinegloss_core::test_util::TestData;
use offlinegloss_core::test_util::llm::{
    Script, ScriptedLoader, ScriptedRule, ScriptedTurn, WRITE_ANSWERS, install_test_model,
    model_catalog_json, write_rules,
};
pub mod fake_ollama;

use offlinegloss_server::{
    AppState, Auth, RequestLog, Server, ServerConfig, Worker, WorkerConfig, router,
};
use tower::ServiceExt;

pub const TOKEN: &str = "test-token-0123456789-abcdefghijklmnopqrstu";

pub const EXPLANATION: &str = r#"{"lemma":"книга","pos":"noun","pronunciation":null,"meaning_in_context":null,"senses":["book"],"examples":[],"notes":null}"#;

/// Explains книгами with [`EXPLANATION`]; translates everything else as 我在 + 读书。.
pub fn script() -> Script {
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

/// [`script`] and the answers to the writing check of `WRITE_TEXT`.
pub fn write_script() -> Script {
    let mut s = script();
    s.rules.extend(write_rules());
    s
}

/// The last answer (grammar) takes 5 s.
pub fn slow_write_script() -> Script {
    let mut s = write_script();
    for r in &mut s.rules {
        if r.contains == WRITE_ANSWERS[3].0 {
            r.turn = ScriptedTurn::slow(&[" "; 200], 25);
        }
    }
    s
}

/// Like [`script`], but translations take `chunks × delay_ms`.
pub fn slow_script(chunks: usize, delay_ms: u64) -> Script {
    let parts: Vec<&str> = std::iter::repeat_n("字", chunks).collect();
    Script {
        fallback: Some(ScriptedTurn::slow(&parts, delay_ms)),
        ..script()
    }
}

/// 009: the model's replacements for "issue" in [`PHRASE_SENTENCE`].
pub const PHRASE_SENTENCE: &str = "We discussed the issue.";
pub const REPLACEMENTS: &str = r#"{"results":[{"text":"matter","register":"neutral","sentence":"We discussed the matter."},{"text":"topic","register":"neutral","sentence":"We talked about the topic."}]}"#;

/// [`script`] with the replacements for [`PHRASE_SENTENCE`]; they come before the writing
/// check's rules, whose prompt starts the same way.
pub fn phrase_script() -> Script {
    let mut s = script();
    s.rules.insert(
        0,
        ScriptedRule {
            contains: PHRASE_SENTENCE.into(),
            seq2seq: false,
            turn: ScriptedTurn::text(&[REPLACEMENTS]),
        },
    );
    s
}

pub struct Env {
    pub data: TestData,
    pub config: PathBuf,
    pub loader: ScriptedLoader,
    pub log: Arc<Mutex<Vec<String>>>,
}

impl Env {
    /// Fixture dictionaries and the model `gen` (active, explain + translate).
    pub fn new(script: Script) -> Self {
        let e = Self::without_model(script);
        install_test_model(&e.data.paths, &e.config, "gen");
        e
    }

    /// [`Env::new`] or [`Env::without_model`] plus the phrase finder fixtures (thesaurus
    /// and idioms).
    pub fn with_phrases(script: Script, model: bool) -> Self {
        let e = if model {
            Self::new(script)
        } else {
            Self::without_model(script)
        };
        offlinegloss_core::test_util::install_phrase_fixtures(&e.data.paths).unwrap();
        e
    }

    /// Fixture dictionaries, no model.
    pub fn without_model(script: Script) -> Self {
        let data = TestData::with_fixtures();
        let config = data.dir.path().join("config.toml");
        Self {
            data,
            config,
            loader: ScriptedLoader::new(script),
            log: Arc::default(),
        }
    }

    pub fn settings(&self) -> Settings {
        Settings::load(&self.config).unwrap()
    }

    /// Changes the settings file.
    pub fn set(&self, f: impl FnOnce(&mut Settings)) {
        let mut s = self.settings();
        f(&mut s);
        s.save(&self.config).unwrap();
    }

    pub fn backend(&self) -> Arc<dyn Backend> {
        Arc::new(LocalBackend::new(
            self.data.paths.clone(),
            self.settings(),
            ModelCatalog::parse(&model_catalog_json(&[])).unwrap(),
            Box::new(self.loader.clone()),
            LocalOptions::default(),
        ))
    }

    pub fn state(&self, auth: Auth, worker: WorkerConfig) -> AppState {
        AppState {
            worker: Worker::start(self.backend(), worker),
            paths: self.data.paths.clone(),
            auth,
            log: RequestLog::Capture(self.log.clone()),
            write: self.settings().write,
        }
    }

    /// The router with [`TOKEN`] and a short queue wait.
    pub fn router(&self) -> Router {
        router(self.state(Auth::Token(TOKEN.into()), quick()))
    }

    pub fn router_with(&self, auth: Auth, worker: WorkerConfig) -> Router {
        router(self.state(auth, worker))
    }

    /// A real server on 127.0.0.1:<free port>; stops when `stop` is sent.
    pub async fn spawn(&self, worker: WorkerConfig) -> Running {
        let server = Server::bind(
            ServerConfig {
                listen: vec!["127.0.0.1:0".parse().unwrap()],
                auth: Auth::Token(TOKEN.into()),
                worker,
                log: RequestLog::Capture(self.log.clone()),
                write: self.settings().write,
            },
            self.backend(),
            self.data.paths.clone(),
        )
        .await
        .unwrap();
        let addr = server.local_addrs()[0];
        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        let task = tokio::spawn(server.run(async {
            let _ = rx.await;
        }));
        Running {
            base: format!("http://{addr}"),
            stop: Some(tx),
            task,
        }
    }

    pub fn log_lines(&self) -> Vec<String> {
        self.log.lock().unwrap().clone()
    }
}

pub struct Running {
    pub base: String,
    pub stop: Option<tokio::sync::oneshot::Sender<()>>,
    pub task: tokio::task::JoinHandle<()>,
}

impl Running {
    pub fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    pub fn client() -> reqwest::Client {
        reqwest::Client::builder()
            .default_headers(
                [(
                    header::AUTHORIZATION,
                    format!("Bearer {TOKEN}").parse().unwrap(),
                )]
                .into_iter()
                .collect(),
            )
            .build()
            .unwrap()
    }
}

/// Queue wait 1 s, idle poll 50 ms.
pub fn quick() -> WorkerConfig {
    WorkerConfig {
        queue_wait: Duration::from_secs(1),
        poll: Duration::from_millis(50),
    }
}

/// A GET with the token.
pub fn get(uri: &str) -> Request<Body> {
    Request::get(uri)
        .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
        .header(header::HOST, "127.0.0.1:7737")
        .body(Body::empty())
        .unwrap()
}

/// A JSON POST with the token.
pub fn post(uri: &str, body: &serde_json::Value) -> Request<Body> {
    post_raw(uri, body.to_string())
}

pub fn post_raw(uri: &str, body: impl Into<Body>) -> Request<Body> {
    Request::post(uri)
        .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
        .header(header::HOST, "127.0.0.1:7737")
        .header(header::CONTENT_TYPE, "application/json")
        .body(body.into())
        .unwrap()
}

pub struct Reply {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
}

impl Reply {
    pub fn json(&self) -> serde_json::Value {
        serde_json::from_slice(&self.body)
            .unwrap_or_else(|e| panic!("not JSON ({e}): {}", String::from_utf8_lossy(&self.body)))
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    /// The error code of an error body.
    pub fn code(&self) -> String {
        self.json()["error"]["code"]
            .as_str()
            .unwrap_or_else(|| panic!("no error code: {}", self.text()))
            .to_owned()
    }

    pub fn events(&self) -> Vec<(String, serde_json::Value)> {
        parse_sse(&self.text())
    }
}

pub async fn send(router: &Router, req: Request<Body>) -> Reply {
    let res = router.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let headers = res.headers().clone();
    let body = res.into_body().collect().await.unwrap().to_bytes().to_vec();
    Reply {
        status,
        headers,
        body,
    }
}

/// `(event, data)` pairs of an SSE body; comments (keep-alive) are skipped.
pub fn parse_sse(text: &str) -> Vec<(String, serde_json::Value)> {
    let mut out = Vec::new();
    for block in text.split("\n\n") {
        let mut name = String::from("message");
        let mut data = String::new();
        for line in block.lines() {
            if let Some(v) = line.strip_prefix("event:") {
                name = v.trim().to_owned();
            } else if let Some(v) = line.strip_prefix("data:") {
                data.push_str(v.strip_prefix(' ').unwrap_or(v));
            }
        }
        if !data.is_empty() {
            out.push((name, serde_json::from_str(&data).unwrap()));
        }
    }
    out
}

/// Event names in order with repeated `status`/`delta` collapsed.
pub fn event_names(events: &[(String, serde_json::Value)]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (n, _) in events {
        if out.last() != Some(n) {
            out.push(n.clone());
        }
    }
    out
}

/// Event names with the check of `findings` events, e.g. `findings:rules`; repeated `status`
/// collapsed.
pub fn check_events(events: &[(String, serde_json::Value)]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (n, d) in events {
        let name = match d["check"].as_str() {
            Some(c) => format!("{n}:{c}"),
            None => n.clone(),
        };
        if out.last() != Some(&name) {
            out.push(name);
        }
    }
    out
}
