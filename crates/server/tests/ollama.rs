//! 003 T048: the Ollama engine against a fake Ollama (research R9, R13): request shape,
//! model per operation, errors, cancellation, info.

mod common;

use std::time::{Duration, Instant};

use common::fake_ollama::{FakeOllama, Reply, down_url, hangup_url};
use common::{EXPLANATION, Env, script};
use offlinegloss_core::api::{ExplainApiRequest, Operation, StreamEvent, TranslateApiRequest};
use offlinegloss_core::backend::Backend;
use offlinegloss_core::cancel::CancelFlag;
use offlinegloss_core::lang::Lang;
use offlinegloss_core::llm::LlmError;
use offlinegloss_core::llm::explain::ExplanationBody;
use offlinegloss_core::llm::grammar;
use offlinegloss_server::ollama::OllamaBackend;
use serde_json::json;

const MEMORY: &str = "model requires more system memory (5.6 GiB) than is available (3.2 GiB)";

/// Explains книгами, translates everything else as 我在 + 读书。.
fn fake(models: &[&str]) -> FakeOllama {
    FakeOllama::start(
        models,
        vec![("книгами", Reply::text(&[EXPLANATION]))],
        Reply::text(&["我在", "读书。"]),
    )
}

/// Fixture dictionaries; Ollama at `url` with `model` (and `translate_model`).
fn env(url: &str, model: &str, translate_model: Option<&str>) -> Env {
    let e = Env::without_model(script());
    e.set(|s| {
        s.server.engine = offlinegloss_core::settings::ServerEngine::Ollama;
        s.server.ollama_url = url.to_owned();
        s.server.ollama_model = Some(model.to_owned());
        s.server.ollama_translate_model = translate_model.map(str::to_owned);
    });
    e
}

fn backend(e: &Env) -> OllamaBackend {
    OllamaBackend::new(e.data.paths.clone(), e.settings()).unwrap()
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

#[test]
fn requests_carry_stream_think_options_format_and_keep_alive() {
    let o = fake(&["gen"]);
    let e = env(&o.url, "gen", None);
    let b = backend(&e);

    let (r, events) = translate(&b, &translate_req("Я читаю книгу."));
    let r = r.unwrap();
    assert_eq!(r.text, "我在读书。");
    assert_eq!(r.model, "gen");
    assert_eq!(r.model_reason, "ollama");
    assert!(r.notes.is_empty());
    let deltas: Vec<&str> = events
        .iter()
        .filter_map(|e| match e {
            StreamEvent::Delta(d) => Some(d.text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(deltas, ["我在", "读书。"]);
    assert!(matches!(&events[0], StreamEvent::Meta(m) if m.model_reason == "ollama"));

    let req = &o.requests()[0];
    assert_eq!(req["model"], "gen");
    assert_eq!(req["stream"], true);
    assert_eq!(req["think"], false);
    assert_eq!(req["keep_alive"], 300, "model.idle_unload_secs");
    let opts = &req["options"];
    assert!((opts["temperature"].as_f64().unwrap() - 0.2).abs() < 1e-6);
    assert!((opts["top_p"].as_f64().unwrap() - 0.9).abs() < 1e-6);
    assert!(opts["num_predict"].as_u64().unwrap() > 0);
    // 010 research R7: the context is sent, and Ollama must refuse instead of cutting.
    assert_eq!(opts["num_ctx"], 4096, "the desktop default");
    assert_eq!(req["truncate"], false);
    assert!(req.get("format").is_none(), "translations are free text");
    let roles: Vec<&str> = req["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["role"].as_str().unwrap())
        .collect();
    assert_eq!(roles.last(), Some(&"user"));

    let x = b
        .explain(&explain_req(), &CancelFlag::new(), &mut |_| {})
        .unwrap();
    assert!(matches!(x.explanation.body, ExplanationBody::Structured(_)));
    assert!(x.explanation.backed_by_dictionary);
    assert_eq!(x.model_reason, "ollama");
    let req = &o.requests()[1];
    assert_eq!(req["format"], grammar::explain_json_schema());
    assert_eq!(req["think"], false);
}

#[test]
fn keep_alive_zero_means_keep_loaded() {
    let o = fake(&["gen"]);
    let e = env(&o.url, "gen", None);
    e.set(|s| s.model.idle_unload_secs = 0);
    translate(&backend(&e), &translate_req("Я читаю книгу."))
        .0
        .unwrap();
    assert_eq!(o.requests()[0]["keep_alive"], -1);
}

#[test]
fn an_unreadable_explanation_is_retried_then_unstructured() {
    let o = FakeOllama::start(&["gen"], vec![], Reply::text(&["not json at all"]));
    let e = env(&o.url, "gen", None);
    let x = backend(&e)
        .explain(&explain_req(), &CancelFlag::new(), &mut |_| {})
        .unwrap();
    assert!(
        matches!(&x.explanation.body, ExplanationBody::Unstructured { text } if text.contains("not json")),
        "{:?}",
        x.explanation.body
    );
    let reqs = o.requests();
    assert_eq!(reqs.len(), 2);
    assert_eq!(reqs[1]["options"]["temperature"], 0.0);
}

#[test]
fn a_model_per_operation() {
    let o = fake(&["gen", "tr"]);
    let e = env(&o.url, "gen", Some("tr"));
    let b = backend(&e);

    let r = translate(&b, &translate_req("Я читаю книгу.")).0.unwrap();
    assert_eq!(r.model, "tr");
    let x = b
        .explain(&explain_req(), &CancelFlag::new(), &mut |_| {})
        .unwrap();
    assert_eq!(x.explanation.model_id, "gen");
    let models: Vec<String> = o
        .requests()
        .iter()
        .map(|r| r["model"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(models, ["tr", "gen"]);

    // A request may name either model …
    let mut req = translate_req("Я читаю книгу.");
    req.model = Some("gen".into());
    let r = translate(&b, &req).0.unwrap();
    assert_eq!(
        (r.model.as_str(), r.model_reason.as_str()),
        ("gen", "explicit")
    );
    // … but no other.
    req.model = Some("llama3".into());
    let err = translate(&b, &req).0.unwrap_err();
    assert_eq!(err.code(), "not_found");
    assert!(err.to_string().contains("llama3"), "{err}");
    assert_eq!(o.requests().len(), 3, "not sent to Ollama");
}

#[test]
fn info_shows_ollama_and_its_models() {
    let o = fake(&["gen", "tr"]);
    let one = backend(&env(&o.url, "gen", None)).info().unwrap();
    assert_eq!(one.engine.kind, "ollama");
    assert_eq!(one.engine.url.as_deref(), Some(o.url.as_str()));
    assert_eq!(one.models.len(), 1);
    assert_eq!(one.models[0].id, "gen");
    assert_eq!(one.models[0].kind, "general");
    assert_eq!(one.models[0].roles, ["explain", "translate"]);
    assert_eq!(one.operations, Operation::ALL);
    assert_eq!(one.languages, Lang::ALL);
    assert!(!one.dictionaries.is_empty());

    let two = backend(&env(&o.url, "gen", Some("tr"))).info().unwrap();
    let roles: Vec<(&str, Vec<String>)> = two
        .models
        .iter()
        .map(|m| (m.id.as_str(), m.roles.clone()))
        .collect();
    assert_eq!(
        roles,
        [
            ("gen", vec!["explain".to_owned()]),
            ("tr", vec!["translate".to_owned()])
        ]
    );
}

#[test]
fn ollama_down_is_engine_unavailable_and_dictionaries_still_answer() {
    let url = down_url();
    let e = env(&url, "gen", None);
    let b = backend(&e);
    let started = Instant::now();
    let err = translate(&b, &translate_req("Я читаю книгу."))
        .0
        .unwrap_err();
    assert!(started.elapsed() < Duration::from_secs(4));
    assert_eq!(err.code(), "engine_unavailable");
    assert!(err.to_string().contains(&url), "{err}");
    assert!(err.to_string().contains("not reachable"), "{err}");

    // Explain: the dictionary event comes first, then the error.
    let mut events = Vec::new();
    let err = b
        .explain(&explain_req(), &CancelFlag::new(), &mut |e| events.push(e))
        .unwrap_err();
    assert_eq!(err.code(), "engine_unavailable");
    assert!(matches!(events[0], StreamEvent::Dictionary(_)));

    // info needs no Ollama.
    assert_eq!(b.info().unwrap().engine.kind, "ollama");
    let warnings = b.check();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("not reachable"), "{warnings:?}");
}

#[test]
fn ollama_dying_while_loading_is_not_called_unreachable() {
    let url = hangup_url();
    let err = translate(
        &backend(&env(&url, "gen", None)),
        &translate_req("Я читаю книгу."),
    )
    .0
    .unwrap_err();
    assert_eq!(err.code(), "engine_unavailable");
    let msg = err.to_string();
    assert!(!msg.contains("not reachable"), "{msg}");
    assert!(msg.contains(&url) && msg.contains("broke off"), "{msg}");
    assert!(msg.contains("out of memory"), "{msg}");
}

#[test]
fn a_missing_model_is_named() {
    let o = fake(&["other"]);
    let e = env(&o.url, "qwen3:8b", None);
    let b = backend(&e);
    let err = translate(&b, &translate_req("Я читаю книгу."))
        .0
        .unwrap_err();
    assert_eq!(err.code(), "engine_unavailable");
    assert!(err.to_string().contains("'qwen3:8b'"), "{err}");
    assert!(err.to_string().contains("ollama pull qwen3:8b"), "{err}");
    let warnings = b.check();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("ollama pull qwen3:8b"), "{warnings:?}");
}

#[test]
fn models_match_with_and_without_the_latest_tag() {
    let o = fake(&["llama3.2:latest"]);
    assert!(backend(&env(&o.url, "llama3.2", None)).check().is_empty());
    assert!(
        backend(&env(&o.url, "llama3.2:latest", None))
            .check()
            .is_empty()
    );
}

#[test]
fn out_of_memory_is_memory() {
    for reply in [
        Reply::Status(500, MEMORY.into()),
        Reply::FailAfter(vec![], MEMORY.into()),
    ] {
        let o = FakeOllama::start(&["gen"], vec![], reply);
        let err = translate(
            &backend(&env(&o.url, "gen", None)),
            &translate_req("Я читаю книгу."),
        )
        .0
        .unwrap_err();
        assert_eq!(err.code(), "memory", "{err}");
        assert!(err.to_string().contains("gen"), "{err}");
        assert!(err.to_string().contains("5.6 GiB"), "{err}");
    }
}

#[test]
fn other_ollama_errors_are_engine_unavailable() {
    let o = FakeOllama::start(
        &["gen"],
        vec![],
        Reply::FailAfter(
            vec!["我在".into()],
            "llama runner process has terminated".into(),
        ),
    );
    let err = translate(
        &backend(&env(&o.url, "gen", None)),
        &translate_req("Я читаю книгу."),
    )
    .0
    .unwrap_err();
    assert_eq!(err.code(), "engine_unavailable");
    assert!(err.to_string().contains("llama runner"), "{err}");
}

#[test]
fn cancel_closes_the_request() {
    let parts: Vec<&str> = std::iter::repeat_n("字", 200).collect();
    let o = FakeOllama::start(&["gen"], vec![], Reply::slow(&parts, 20));
    let e = env(&o.url, "gen", None);
    let b = backend(&e);
    let cancel = CancelFlag::new();
    let flag = cancel.clone();
    let mut deltas = 0;
    let started = Instant::now();
    let r = b.translate(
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
    assert!(started.elapsed() < Duration::from_secs(1));
    let deadline = Instant::now() + Duration::from_secs(1);
    while o.closed_early() == 0 {
        assert!(Instant::now() < deadline, "Ollama's stream was not closed");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn needs_a_model() {
    let e = Env::without_model(script());
    e.set(|s| s.server.engine = offlinegloss_core::settings::ServerEngine::Ollama);
    let err = OllamaBackend::new(e.data.paths.clone(), e.settings())
        .err()
        .expect("no model configured");
    assert!(err.contains("--ollama-model"), "{err}");
}

#[tokio::test]
async fn the_api_reports_ollama() {
    let o = fake(&["gen"]);
    let e = env(&o.url, "gen", None);
    let state = offlinegloss_server::AppState {
        worker: offlinegloss_server::Worker::start(
            std::sync::Arc::new(backend(&e)),
            common::quick(),
        ),
        paths: e.data.paths.clone(),
        auth: offlinegloss_server::Auth::Token(common::TOKEN.into()),
        log: offlinegloss_server::RequestLog::Capture(e.log.clone()),
        write: Default::default(),
    };
    let router = offlinegloss_server::router(state);
    let info = common::send(&router, common::get("/v1/info")).await.json();
    assert_eq!(info["engine"], json!({ "kind": "ollama", "url": o.url }));
    let r = common::send(
        &router,
        common::post(
            "/v1/translate",
            &json!({ "text": "Я читаю книгу.", "to": "zh" }),
        ),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.json()["text"], "我在读书。");
    assert_eq!(r.json()["model_reason"], "ollama");
    // The log names the Ollama model, never the text.
    let log = e.log_lines().join("\n");
    assert!(
        log.contains("translate 200") && log.contains(" gen"),
        "{log}"
    );
    assert!(!log.contains("книгу"), "{log}");
}

/// 008 T060: the writing check asks with a JSON schema and uses the explain model.
#[test]
fn writing_check_and_wordings() {
    use offlinegloss_core::api::WordingsRequest;
    use offlinegloss_core::test_util::llm::{WRITE_ANSWERS, WRITE_TEXT};
    use offlinegloss_core::write::CheckRequest;
    let o = FakeOllama::start(
        &["gen", "mt"],
        WRITE_ANSWERS
            .iter()
            .map(|(k, a)| (*k, Reply::text(&[a])))
            .collect(),
        Reply::text(&["?"]),
    );
    let e = env(&o.url, "gen", Some("mt"));
    let b = backend(&e);
    let mut events = Vec::new();
    let (a, run) = b
        .write_analyze(
            &CheckRequest::new(WRITE_TEXT),
            &CancelFlag::new(),
            &mut |ev| events.push(ev.name()),
        )
        .unwrap();
    assert_eq!(a.intent.as_str(), "request");
    assert!(a.skipped.is_empty() && !a.findings.is_empty());
    assert_eq!((run.id.as_str(), run.reason.as_str()), ("gen", "ollama"));
    assert_eq!(
        events,
        ["meta", "findings", "findings", "findings", "findings"]
    );

    let start = WRITE_TEXT.find("utilize").unwrap();
    let w = b
        .write_wordings(
            &WordingsRequest {
                text: WRITE_TEXT.into(),
                start,
                end: start + 7,
                problem: None,
                needs_fact: false,
                format: None,
                audience: None,
                model: None,
                stream: false,
            },
            &CancelFlag::new(),
            &mut |_| {},
        )
        .unwrap();
    assert_eq!(w.suggestions, ["We use the new contract."]);
    let requests = o.requests();
    assert_eq!(requests.len(), 5);
    for r in requests {
        assert_eq!(r["model"], "gen");
        assert!(r["format"]["type"].is_string(), "{r}");
    }
}

/// 010 research R7: nothing is cut without an error. A prompt over the context is refused, an
/// answer stopped by the context is an error, and an Ollama that read far less than it got is
/// too old.
#[test]
fn nothing_is_cut_without_an_error() {
    let context =
        "request (6120 tokens) exceeds the available context size (4096 tokens), try increasing it";
    let o = FakeOllama::start(&["gen"], vec![], Reply::Status(400, context.into()));
    let err = translate(
        &backend(&env(&o.url, "gen", None)),
        &translate_req("Я читаю книгу."),
    )
    .0
    .unwrap_err();
    assert!(
        matches!(
            err,
            LlmError::ContextFull {
                tokens: 6120,
                n_ctx: 4096
            }
        ),
        "{err:?}"
    );
    assert_eq!(err.code(), "invalid_input");

    // Stopped by the end of the context: fewer tokens than asked for.
    let o = FakeOllama::start(&["gen"], vec![], Reply::ended(&["我在"], "length", None));
    let err = translate(
        &backend(&env(&o.url, "gen", None)),
        &translate_req("Я читаю книгу."),
    )
    .0
    .unwrap_err();
    assert!(matches!(err, LlmError::AnswerCut), "{err:?}");

    // An Ollama that cut the prompt from its start.
    let long = "Я читаю книгу. ".repeat(200);
    let o = FakeOllama::start(&["gen"], vec![], Reply::ended(&["我在"], "stop", Some(40)));
    let err = translate(&backend(&env(&o.url, "gen", None)), &translate_req(&long))
        .0
        .unwrap_err();
    assert_eq!(err.code(), "engine_unavailable");
    assert!(err.to_string().contains("too old"), "{err}");
    // A count that fits is fine.
    let o = FakeOllama::start(
        &["gen"],
        vec![],
        Reply::ended(&["我在", "读书。"], "stop", Some(900)),
    );
    let r = translate(&backend(&env(&o.url, "gen", None)), &translate_req(&long)).0;
    assert!(r.is_ok(), "{r:?}");

    // `model.context` is what is sent.
    let o = fake(&["gen"]);
    let e = env(&o.url, "gen", None);
    e.set(|s| s.model.context = 8192);
    let _ = translate(&backend(&e), &translate_req("Я читаю книгу."));
    assert_eq!(o.requests()[0]["options"]["num_ctx"], 8192);
}
