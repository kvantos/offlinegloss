//! 003 T031: `RemoteBackend` against the real server on 127.0.0.1:0 behaves like
//! `LocalBackend` with the same scripted engine (FR-029; constitution V; research R10).
//! T047: the same suite with Ollama as the engine (a fake Ollama), where the server's
//! answers must equal `OllamaBackend`'s own (SC-009).

#[path = "../../server/tests/common/fake_ollama.rs"]
mod fake_ollama;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use offlinegloss_core::api::{
    ErrorCode, ExplainApiRequest, Operation, StreamEvent, TranslateApiRequest, WordingsRequest,
};
use offlinegloss_core::backend::{Backend, LocalBackend, LocalOptions};
use offlinegloss_core::cancel::CancelFlag;
use offlinegloss_core::lang::Lang;
use offlinegloss_core::llm::LlmError;
use offlinegloss_core::llm::catalog::ModelCatalog;
use offlinegloss_core::phrase::{Part, PhraseQuery};
use offlinegloss_core::settings::Settings;
use offlinegloss_core::test_util::TestData;
use offlinegloss_core::test_util::llm::{
    Script, ScriptedLoader, ScriptedRule, ScriptedTurn, WRITE_ANSWERS, WRITE_TEXT,
    install_test_model, model_catalog_json, write_rules,
};
use offlinegloss_core::write::CheckRequest;
use offlinegloss_remote::RemoteBackend;
use offlinegloss_remote::backend::is_unreachable;
use offlinegloss_server::ollama::OllamaBackend;
use offlinegloss_server::{Auth, RequestLog, Server, ServerConfig, WorkerConfig};

use fake_ollama::{FakeOllama, Reply};

const TOKEN: &str = "contract-token-0123456789-abcdefghijklmnop";

const EXPLANATION: &str = r#"{"lemma":"книга","pos":"noun","pronunciation":null,"meaning_in_context":null,"senses":["book"],"examples":[],"notes":null}"#;

/// 009: the model's replacements for "issue" in "We discussed the issue."; one changes
/// more than the word and is dropped by the checks.
const REPLACEMENTS: &str = r#"{"results":[{"text":"matter","register":"neutral","sentence":"We discussed the matter."},{"text":"topic","register":"neutral","sentence":"We talked about the topic."}]}"#;

fn script() -> Script {
    // The replacements first: their prompt starts like the writing check's wordings.
    let mut rules = vec![
        ScriptedRule {
            contains: "We discussed the issue.".into(),
            seq2seq: false,
            turn: ScriptedTurn::text(&[REPLACEMENTS]),
        },
        ScriptedRule {
            contains: "книгами".into(),
            seq2seq: false,
            turn: ScriptedTurn::text(&[EXPLANATION]),
        },
    ];
    rules.extend(write_rules());
    Script {
        rules,
        fallback: Some(ScriptedTurn::text(&["我在", "读书。"])),
        ..Script::default()
    }
}

/// What generates: the scripted local engine or a fake Ollama with the same answers.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Engine {
    Scripted,
    Ollama,
}

/// Translations come as 我在 + 读书。, or slowly as 200 × 字 (20 ms apart).
#[derive(Debug, Clone, Copy, PartialEq)]
enum Pace {
    Quick,
    Slow,
}

/// Fixture dictionaries, a model (or none) and a backend over them.
struct Data {
    data: TestData,
    engine: Engine,
    script: Script,
    /// Ollama: the fake, absent when there is to be no model (Ollama not running).
    ollama: Option<FakeOllama>,
}

impl Data {
    fn new(engine: Engine, pace: Pace, model: bool) -> Self {
        let data = TestData::with_fixtures();
        let config = data.dir.path().join("config.toml");
        let slow: Vec<&str> = std::iter::repeat_n("字", 200).collect();
        let mut script = script();
        if pace == Pace::Slow {
            script.fallback = Some(ScriptedTurn::slow(&slow, 20));
        }
        let mut ollama = None;
        match engine {
            Engine::Scripted => {
                if model {
                    install_test_model(&data.paths, &config, "gen");
                }
            }
            Engine::Ollama => {
                let fallback = match pace {
                    Pace::Quick => Reply::text(&["我在", "读书。"]),
                    Pace::Slow => Reply::slow(&slow, 20),
                };
                let mut rules = vec![
                    ("We discussed the issue.", Reply::text(&[REPLACEMENTS])),
                    ("книгами", Reply::text(&[EXPLANATION])),
                ];
                rules.extend(WRITE_ANSWERS.iter().map(|(k, a)| (*k, Reply::text(&[a]))));
                let fake = model.then(|| FakeOllama::start(&["gen"], rules, fallback));
                let url = fake
                    .as_ref()
                    .map_or_else(fake_ollama::down_url, |f| f.url.clone());
                let mut s = Settings::load(&config).unwrap();
                s.server.engine = offlinegloss_core::settings::ServerEngine::Ollama;
                s.server.ollama_url = url;
                s.server.ollama_model = Some("gen".into());
                s.save(&config).unwrap();
                ollama = fake;
            }
        }
        Self {
            data,
            engine,
            script,
            ollama,
        }
    }

    fn backend(&self) -> Arc<dyn Backend> {
        let settings = Settings::load(&self.data.dir.path().join("config.toml")).unwrap();
        match self.engine {
            Engine::Scripted => Arc::new(LocalBackend::new(
                self.data.paths.clone(),
                settings,
                ModelCatalog::parse(&model_catalog_json(&[])).unwrap(),
                Box::new(ScriptedLoader::new(self.script.clone())),
                LocalOptions::default(),
            )),
            Engine::Ollama => {
                Arc::new(OllamaBackend::new(self.data.paths.clone(), settings).unwrap())
            }
        }
    }
}

/// The server on its own thread and runtime; stops when dropped.
struct Running {
    base: String,
    log: Arc<Mutex<Vec<String>>>,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Running {
    fn start(d: &Data) -> Self {
        let log: Arc<Mutex<Vec<String>>> = Arc::default();
        let backend = d.backend();
        let paths = d.data.paths.clone();
        let (addr_tx, addr_rx) = std::sync::mpsc::channel();
        let (stop, stop_rx) = tokio::sync::oneshot::channel::<()>();
        let config = ServerConfig {
            listen: vec!["127.0.0.1:0".parse().unwrap()],
            auth: Auth::Token(TOKEN.into()),
            worker: WorkerConfig {
                queue_wait: Duration::from_secs(1),
                poll: Duration::from_millis(50),
            },
            log: RequestLog::Capture(log.clone()),
            write: Default::default(),
        };
        let thread = std::thread::spawn(move || {
            let rt = tokio::runtime::Runtime::new().unwrap();
            rt.block_on(async move {
                let server = Server::bind(config, backend, paths).await.unwrap();
                addr_tx.send(server.local_addrs()[0]).unwrap();
                server
                    .run(async {
                        let _ = stop_rx.await;
                    })
                    .await;
            });
        });
        let addr = addr_rx.recv().unwrap();
        Self {
            base: format!("http://{addr}"),
            log,
            stop: Some(stop),
            thread: Some(thread),
        }
    }

    fn client(&self) -> RemoteBackend {
        RemoteBackend::new(&self.base, Some(TOKEN)).unwrap()
    }

    fn log_lines(&self) -> Vec<String> {
        self.log.lock().unwrap().clone()
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if let Some(s) = self.stop.take() {
            let _ = s.send(());
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn translate_req(text: &str) -> TranslateApiRequest {
    TranslateApiRequest {
        text: text.into(),
        to: Some(Lang::Zh),
        from: None,
        model: None,
        stream: false,
    }
}

fn explain_req() -> ExplainApiRequest {
    ExplainApiRequest {
        word: "книгами".into(),
        context: Some("Он пришёл домой с книгами.".into()),
        lang: Some(Lang::En),
        from: None,
        model: None,
        stream: false,
    }
}

fn wordings_req() -> WordingsRequest {
    let start = WRITE_TEXT.find("utilize").unwrap();
    WordingsRequest {
        text: WRITE_TEXT.into(),
        start,
        end: start + 7,
        problem: Some("A simpler word.".into()),
        needs_fact: false,
        format: None,
        audience: None,
        model: None,
        stream: false,
    }
}

fn phrase_req() -> PhraseQuery {
    PhraseQuery {
        sentence: Some("We discussed the issue.".into()),
        parts: vec![Part::Model],
        ..PhraseQuery::new("issue")
    }
}

fn translate(
    b: &dyn Backend,
    req: &TranslateApiRequest,
) -> (
    Result<offlinegloss_core::api::TranslateResult, LlmError>,
    Vec<StreamEvent>,
) {
    let mut events = Vec::new();
    let r = b.translate(req, &CancelFlag::new(), &mut |e| events.push(e));
    (r, events)
}

fn explain(
    b: &dyn Backend,
    req: &ExplainApiRequest,
) -> (
    Result<offlinegloss_core::api::ExplainResult, LlmError>,
    Vec<StreamEvent>,
) {
    let mut events = Vec::new();
    let r = b.explain(req, &CancelFlag::new(), &mut |e| events.push(e));
    (r, events)
}

fn api_code(e: &LlmError) -> ErrorCode {
    match e {
        LlmError::Api(a) => a.code,
        other => panic!("expected an API error, got {other:?}"),
    }
}

#[test]
fn same_results_and_events_as_local() {
    same_results_and_events(Engine::Scripted);
}

#[test]
fn ollama_same_results_and_events_as_local() {
    same_results_and_events(Engine::Ollama);
}

fn same_results_and_events(engine: Engine) {
    let local = Data::new(engine, Pace::Quick, true);
    let served = Data::new(engine, Pace::Quick, true);
    let server = Running::start(&served);
    let remote = server.client();
    let local = local.backend();

    for _ in 0..2 {
        // Twice: the first request loads a local model (status events), the second does not.
        let (l, le) = translate(local.as_ref(), &translate_req("Я читаю книгу."));
        let (r, re) = translate(&remote, &translate_req("Я читаю книгу."));
        let (mut l, mut r) = (l.unwrap(), r.unwrap());
        assert_eq!(r.text, "我在读书。");
        (l.ms, r.ms) = (0, 0);
        assert_eq!(l, r);
        assert_eq!(le, re);
    }

    let (l, le) = explain(local.as_ref(), &explain_req());
    let (r, re) = explain(&remote, &explain_req());
    let (l, r) = (l.unwrap(), r.unwrap());
    assert_eq!(l, r);
    assert_eq!(le, re);
    assert!(matches!(re[0], StreamEvent::Dictionary(_)));
    assert!(r.explanation.backed_by_dictionary);

    // 008: the writing check. The answers of the model stay on the server.
    let run = |b: &dyn Backend| {
        let mut events = Vec::new();
        let req = CheckRequest::new(WRITE_TEXT);
        let (mut a, mut m) = b
            .write_analyze(&req, &CancelFlag::new(), &mut |e| events.push(e))
            .unwrap();
        a.answers.clear();
        m.ms = 0;
        (a, m, events)
    };
    let (l, r) = (run(local.as_ref()), run(&remote));
    assert!(!r.0.findings.is_empty() && r.2.len() >= 5);
    assert_eq!(l, r);
    let run = |b: &dyn Backend| {
        let mut events = Vec::new();
        let mut w = b
            .write_wordings(&wordings_req(), &CancelFlag::new(), &mut |e| events.push(e))
            .unwrap();
        w.ms = 0;
        (w, events)
    };
    let (l, r) = (run(local.as_ref()), run(&remote));
    assert_eq!(r.0.suggestions, ["We use the new contract."]);
    assert_eq!(l, r);

    // 011: chosen paragraphs of an Org text, and the sentence in it.
    let text = format!("* Notes\n\nWe left early.\n\n{WRITE_TEXT}");
    let run = |b: &dyn Backend| {
        let req = CheckRequest {
            paragraphs: vec!["1".parse().unwrap()],
            format: Some(offlinegloss_core::structure::Format::Org),
            only: Some(vec![
                offlinegloss_core::write::Category::LongParagraph,
                offlinegloss_core::write::Category::Grammar,
            ]),
            ..CheckRequest::new(text.clone())
        };
        let mut a = b
            .write_analyze(&req, &CancelFlag::new(), &mut |_| {})
            .unwrap()
            .0;
        a.answers.clear();
        a
    };
    assert_eq!(run(local.as_ref()), run(&remote));
    let at = text.chars().position(|c| c == 'l').unwrap();
    let run = |b: &dyn Backend| {
        let req = WordingsRequest {
            text: text.clone(),
            start: at,
            end: at + 4,
            format: Some(offlinegloss_core::structure::Format::Org),
            ..wordings_req()
        };
        b.write_wordings(&req, &CancelFlag::new(), &mut |_| {})
            .unwrap()
            .place
    };
    assert_eq!(run(&remote).quote, "We left early.");
    assert_eq!(run(local.as_ref()), run(&remote));

    // 009: the model part of a phrase search, checked where the model runs.
    let run = |b: &dyn Backend| {
        let mut events = Vec::new();
        let mut p = b
            .phrase_model(&phrase_req(), &CancelFlag::new(), &mut |e| events.push(e))
            .unwrap();
        p.model.ms = 0;
        (p, events)
    };
    let (l, r) = (run(local.as_ref()), run(&remote));
    assert_eq!(r.0.groups.len(), 1);
    assert_eq!(
        r.0.groups[0].results[0].sentence.as_deref(),
        Some("We discussed the matter.")
    );
    assert_eq!(
        r.0.groups[0].results.len(),
        1,
        "the second changed the sentence"
    );
    assert_eq!(l, r);

    let mut info = remote.info().unwrap();
    let mut want = local.info().unwrap();
    if engine == Engine::Ollama {
        // Each side has its own fake Ollama.
        assert_eq!(info.engine.kind, "ollama");
        assert_eq!(
            info.engine.url,
            served.ollama.as_ref().map(|o| o.url.clone())
        );
        (info.engine.url, want.engine.url) = (None, None);
    }
    assert_eq!(info, want);
    assert_eq!(info.operations, Operation::ALL);
    assert_eq!(
        remote.host_port(),
        server.base.trim_start_matches("http://")
    );
}

#[test]
fn errors_map_back() {
    errors_map_back_with(Engine::Scripted);
}

#[test]
fn ollama_errors_map_back() {
    errors_map_back_with(Engine::Ollama);
}

fn errors_map_back_with(engine: Engine) {
    // No model: none installed, or Ollama not running.
    let served = Data::new(engine, Pace::Quick, false);
    let server = Running::start(&served);
    let remote = server.client();

    let (r, _) = translate(&remote, &translate_req("Я читаю книгу."));
    let e = r.unwrap_err();
    let (direct, _) = translate(served.backend().as_ref(), &translate_req("Я читаю книгу."));
    let direct = direct.unwrap_err();
    let want = match engine {
        Engine::Scripted => ErrorCode::ModelNeeded,
        Engine::Ollama => ErrorCode::EngineUnavailable,
    };
    assert_eq!(api_code(&e), want);
    assert_eq!(e.code(), direct.code());
    assert_eq!(e.to_string(), direct.to_string());

    let (r, _) = translate(&remote, &translate_req("   "));
    assert_eq!(api_code(&r.unwrap_err()), ErrorCode::InvalidInput);

    // A 404 about the request (unknown model) is not "does not offer".
    let mut req = translate_req("Я читаю книгу.");
    req.model = Some("nope".into());
    let (r, _) = translate(&remote, &req);
    let e = r.unwrap_err();
    assert_eq!(api_code(&e), ErrorCode::NotFound);
    assert!(!e.to_string().contains("does not offer"), "{e}");

    // Wrong token: the hint, code unauthorized.
    let wrong = RemoteBackend::new(&server.base, Some("wrong")).unwrap();
    let (r, _) = translate(&wrong, &translate_req("Я читаю книгу."));
    let e = r.unwrap_err();
    assert_eq!(api_code(&e), ErrorCode::Unauthorized);
    assert!(e.to_string().contains("offlinegloss server token"), "{e}");
    assert_eq!(
        api_code(&wrong.info().unwrap_err()),
        ErrorCode::Unauthorized
    );
    // health needs no token.
    assert_eq!(wrong.health().unwrap().api_version, 1);
}

#[test]
fn unreachable_within_three_seconds() {
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let remote = RemoteBackend::new(&format!("http://127.0.0.1:{port}"), Some(TOKEN)).unwrap();
    let started = Instant::now();
    let (r, events) = translate(&remote, &translate_req("Я читаю книгу."));
    let e = r.unwrap_err();
    assert!(started.elapsed() < Duration::from_secs(3));
    assert!(events.is_empty());
    assert!(is_unreachable(&e), "{e:?}");
    assert_eq!(e.code(), "engine_unavailable");
    assert_eq!(
        e.to_string(),
        format!(
            "server http://127.0.0.1:{port} is unreachable; translating needs the server or a \
             local model (use --local)"
        )
    );
    let (r, _) = explain(&remote, &explain_req());
    assert!(r.unwrap_err().to_string().contains("explaining needs"));
}

#[test]
fn cancel_closes_the_stream_and_the_server_stops() {
    cancel_closes_the_stream(Engine::Scripted);
}

#[test]
fn ollama_cancel_closes_the_stream_and_the_server_stops() {
    cancel_closes_the_stream(Engine::Ollama);
}

fn cancel_closes_the_stream(engine: Engine) {
    let served = Data::new(engine, Pace::Slow, true);
    let server = Running::start(&served);
    let remote = server.client();
    let cancel = CancelFlag::new();
    let mut deltas = 0;
    let started = Instant::now();
    let flag = cancel.clone();
    let r = remote.translate(
        &translate_req("Я читаю книгу."),
        &cancel,
        &mut |e| {
            if matches!(e, StreamEvent::Delta(_)) {
                deltas += 1;
                if deltas == 3 {
                    flag.cancel();
                }
            }
        },
    );
    assert!(matches!(r, Err(LlmError::Cancelled)), "{r:?}");
    assert!(started.elapsed() < Duration::from_secs(2));
    // The server logs the request as ended by the client (499) within a second.
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        if server
            .log_lines()
            .iter()
            .any(|l| l.contains("translate 499"))
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "no 499 in {:?}",
            server.log_lines()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    // The model is free again: the next request is not `busy`.
    let quick = remote.translate(
        &translate_req("Я читаю книгу."),
        &CancelFlag::new(),
        &mut |_| {},
    );
    assert!(quick.is_ok(), "{quick:?}");
    if let Some(o) = &served.ollama {
        // The server closed its request to Ollama too.
        assert!(o.closed_early() >= 1);
    }
}

/// An older server: offers lookup and suggest only (research R10).
fn older_server(info_ok: bool) -> (String, std::thread::JoinHandle<()>) {
    server_of(info_ok, &["lookup", "suggest"])
}

/// A server of version 0.0.9 that lists `operations` and no `features`.
fn server_of(
    info_ok: bool,
    operations: &'static [&'static str],
) -> (String, std::thread::JoinHandle<()>) {
    server_with(info_ok, operations, None, Arc::default())
}

/// As [`server_of`], with `features`. It has no path for a check: `bodies` keeps what it was
/// asked.
fn server_with(
    info_ok: bool,
    operations: &'static [&'static str],
    features: Option<&'static [&'static str]>,
    bodies: Arc<Mutex<Vec<String>>>,
) -> (String, std::thread::JoinHandle<()>) {
    use axum::Json;
    use axum::http::StatusCode;
    use axum::response::IntoResponse;
    use axum::routing::get;
    let app = axum::Router::new()
        .route(
            "/v1/health",
            get(|| async {
                Json(serde_json::json!({
                    "status": "ok", "server_version": "0.0.9", "api_version": 1
                }))
            }),
        )
        .route(
            "/v1/info",
            get(move || async move {
                if !info_ok {
                    return (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(serde_json::json!({})),
                    )
                        .into_response();
                }
                let mut info = serde_json::json!({
                    "server_version": "0.0.9", "api_version": 1,
                    "engine": {"kind": "local"}, "models": [], "languages": ["zh", "en", "ru"],
                    "dictionaries": [], "operations": operations
                });
                if let Some(f) = features {
                    info["features"] = serde_json::json!(f);
                }
                Json(info).into_response()
            }),
        )
        .fallback(move |body: String| async move {
            bodies.lock().unwrap().push(body);
            (
                StatusCode::NOT_FOUND,
                Json(
                    serde_json::json!({"error": {"code": "not_found", "message": "unknown path"}}),
                ),
            )
        });
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let addr = listener.local_addr().unwrap();
    let thread = std::thread::spawn(move || {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async move {
            let l = tokio::net::TcpListener::from_std(listener).unwrap();
            let _ = tokio::time::timeout(Duration::from_secs(20), axum::serve(l, app)).await;
        });
    });
    (format!("http://{addr}"), thread)
}

#[test]
fn an_older_server_names_the_missing_operation() {
    for info_ok in [true, false] {
        let (base, _t) = older_server(info_ok);
        let remote = RemoteBackend::new(&base, Some(TOKEN)).unwrap();
        let (r, _) = explain(&remote, &explain_req());
        let e = r.unwrap_err();
        assert_eq!(e.code(), "engine_unavailable");
        assert_eq!(
            e.to_string(),
            format!(
                "the server at {base} (OfflineGloss 0.0.9) does not offer explain; update \
                 OfflineGloss on the server"
            )
        );
        assert!(!is_unreachable(&e));
        let never = CancelFlag::new();
        let check = remote
            .write_analyze(&CheckRequest::new(WRITE_TEXT), &never, &mut |_| {})
            .unwrap_err();
        let wordings = remote
            .write_wordings(&wordings_req(), &never, &mut |_| {})
            .unwrap_err();
        let phrases = remote
            .phrase_model(&phrase_req(), &never, &mut |_| {})
            .unwrap_err();
        for (e, what) in [
            (check, "the AI writing check"),
            (wordings, "other wordings"),
            (phrases, "phrase search"),
        ] {
            let want = format!("(OfflineGloss 0.0.9) does not offer {what}; update");
            assert!(e.to_string().contains(&want), "{e}");
        }
    }
}

/// 010 R11 (FR-025): a server of 008 is not sent what it cannot do; it says it is older.
#[test]
fn an_008_server_is_not_asked_for_long_texts_or_choices() {
    let (base, _t) = server_of(
        true,
        &["lookup", "suggest", "write_check", "write_wordings"],
    );
    let remote = RemoteBackend::new(&base, Some(TOKEN)).unwrap();
    let never = CancelFlag::new();
    let long = "We left early. ".repeat(800);
    let only = CheckRequest {
        only: Some(vec![offlinegloss_core::write::Category::Grammar]),
        ..CheckRequest::new(WRITE_TEXT)
    };
    let sections = CheckRequest {
        sections: vec![offlinegloss_core::write::parts::SectionRef::Number(1)],
        ..CheckRequest::new(WRITE_TEXT)
    };
    for req in [CheckRequest::new(long), only, sections] {
        let e = remote.write_analyze(&req, &never, &mut |_| {}).unwrap_err();
        assert!(matches!(e, LlmError::ServerTooOld(_)), "{e:?}");
        assert_eq!(e.code(), "engine_unavailable");
        assert!(
            e.to_string()
                .contains("the server is older than this client"),
            "{e}"
        );
    }
    // A short check without choices is sent as before (here the fake has no such path).
    let e = remote
        .write_analyze(&CheckRequest::new(WRITE_TEXT), &never, &mut |_| {})
        .unwrap_err();
    assert!(!matches!(e, LlmError::ServerTooOld(_)), "{e:?}");
}

/// 011: a server of 010 is not asked for paragraphs or Org files, and still does the rest. It
/// is not sent the name `long_paragraph`, which it does not know.
#[test]
fn a_010_server_keeps_what_it_can_do() {
    use offlinegloss_core::structure::Format;
    use offlinegloss_core::write::Category;
    let bodies: Arc<Mutex<Vec<String>>> = Arc::default();
    let (base, _t) = server_with(
        true,
        &["write_check", "write_wordings", "write_sections"],
        Some(&["write_long", "write_only", "write_sections"]),
        bodies.clone(),
    );
    let remote = RemoteBackend::new(&base, Some(TOKEN)).unwrap();
    let never = CancelFlag::new();
    let paragraphs = CheckRequest {
        paragraphs: vec!["2-3".parse().unwrap()],
        ..CheckRequest::new(WRITE_TEXT)
    };
    let org = CheckRequest {
        format: Some(Format::Org),
        ..CheckRequest::new(WRITE_TEXT)
    };
    let wordings = WordingsRequest {
        format: Some(Format::Org),
        ..wordings_req()
    };
    for e in [
        remote
            .write_analyze(&paragraphs, &never, &mut |_| {})
            .unwrap_err(),
        remote.write_analyze(&org, &never, &mut |_| {}).unwrap_err(),
        remote
            .write_wordings(&wordings, &never, &mut |_| {})
            .unwrap_err(),
    ] {
        assert!(matches!(e, LlmError::ServerTooOld(_)), "{e:?}");
        assert!(e.to_string().contains("older than this client"), "{e}");
    }
    assert!(bodies.lock().unwrap().is_empty(), "nothing was sent");

    let only = CheckRequest {
        only: Some(vec![Category::LongParagraph, Category::Tone]),
        ..CheckRequest::new(WRITE_TEXT)
    };
    let e = remote
        .write_analyze(&only, &never, &mut |_| {})
        .unwrap_err();
    assert!(!matches!(e, LlmError::ServerTooOld(_)), "{e:?}");
    let _ = remote.write_wordings(&wordings_req(), &never, &mut |_| {});
    let bodies = bodies.lock().unwrap();
    assert_eq!(bodies.len(), 2, "{bodies:?}");
    let v: serde_json::Value = serde_json::from_str(&bodies[0]).unwrap();
    assert_eq!(v["only"], serde_json::json!(["long_sentence", "tone"]));
    assert!(
        v.get("paragraphs").is_none() && v.get("format").is_none(),
        "{v}"
    );
}
