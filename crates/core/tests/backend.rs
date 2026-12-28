//! 003 T005: `LocalBackend` with the scripted engine (research R2; data-model.md §3
//! StreamEvent, §4 Loaded model).

use std::path::PathBuf;
use std::time::{Duration, Instant};

use offlinegloss_core::api::{
    ErrorCode, ExplainApiRequest, LoadState, StreamEvent, TranslateApiRequest, WordingsRequest,
    api_error,
};
use offlinegloss_core::backend::{Backend, LocalBackend, LocalOptions, MemoryNotice};
use offlinegloss_core::cancel::CancelFlag;
use offlinegloss_core::dict::{LookupQuery, lookup, registry as dict_registry};
use offlinegloss_core::lang::Lang;
use offlinegloss_core::llm::catalog::ModelCatalog;
use offlinegloss_core::llm::explain::{self, ExplainRequest};
use offlinegloss_core::llm::registry;
use offlinegloss_core::llm::translate::TranslateRequest;
use offlinegloss_core::llm::{LlmError, service};
use offlinegloss_core::settings::Settings;
use offlinegloss_core::test_util::TestData;
use offlinegloss_core::test_util::llm::{
    Script, ScriptedEngine, ScriptedLoader, ScriptedRule, ScriptedTurn, install_test_model,
    model_catalog_json, publish_test_model,
};
use offlinegloss_core::write::{CheckRequest, Intent};

const EXPLANATION: &str = r#"{"lemma":"книга","pos":"noun","pronunciation":null,"meaning_in_context":null,"senses":["book"],"examples":[],"notes":null}"#;

struct Env {
    data: TestData,
    config: PathBuf,
}

impl Env {
    fn new() -> Self {
        let data = TestData::with_fixtures();
        let config = data.dir.path().join("config.toml");
        Self { data, config }
    }

    fn install(&self, id: &str) {
        install_test_model(&self.data.paths, &self.config, id);
    }

    fn settings(&self) -> Settings {
        Settings::load(&self.config).unwrap()
    }

    fn backend(&self, loader: &ScriptedLoader) -> LocalBackend {
        self.backend_with(
            loader,
            self.settings(),
            empty_catalog(),
            LocalOptions::default(),
        )
    }

    fn backend_with(
        &self,
        loader: &ScriptedLoader,
        settings: Settings,
        catalog: ModelCatalog,
        options: LocalOptions,
    ) -> LocalBackend {
        LocalBackend::new(
            self.data.paths.clone(),
            settings,
            catalog,
            Box::new(loader.clone()),
            options,
        )
    }
}

fn empty_catalog() -> ModelCatalog {
    ModelCatalog::parse(&model_catalog_json(&[])).unwrap()
}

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

fn translate_req(text: &str, to: Lang) -> TranslateApiRequest {
    TranslateApiRequest {
        text: text.into(),
        to: Some(to),
        from: None,
        model: None,
        stream: false,
    }
}

fn explain_req(word: &str) -> ExplainApiRequest {
    ExplainApiRequest {
        word: word.into(),
        context: None,
        lang: Some(Lang::En),
        from: None,
        model: None,
        stream: false,
    }
}

/// Event names in order, with `status` events collapsed to `loading` / `loaded`.
fn names(events: &[StreamEvent]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for e in events {
        let n = match e {
            StreamEvent::Status(s) if s.state == LoadState::Loading => "loading".to_owned(),
            StreamEvent::Status(_) => "loaded".to_owned(),
            other => other.name().to_owned(),
        };
        if out.last() != Some(&n) || n == "delta" {
            out.push(n);
        }
    }
    out
}

#[test]
fn translate_equals_service_and_streams_meta_status_delta() {
    let e = Env::new();
    e.install("gen");
    let loader = ScriptedLoader::new(script());
    let b = e.backend(&loader);
    let mut events = Vec::new();
    let r = b
        .translate(
            &translate_req("Я читаю книгу.", Lang::Zh),
            &CancelFlag::new(),
            &mut |ev| events.push(ev),
        )
        .unwrap();
    assert_eq!(
        names(&events),
        ["meta", "loading", "loaded", "delta", "delta"]
    );
    let StreamEvent::Meta(m) = &events[0] else {
        panic!()
    };
    assert_eq!(
        (m.model.as_str(), m.model_reason.as_str(), m.detected_from),
        ("gen", "active", Some(Lang::Ru))
    );

    // The same text, model and parts as the service on the same engine.
    let engine = ScriptedEngine::with_info(script(), "gen", 4096);
    let direct = service::translate(
        &engine,
        &TranslateRequest {
            text: "Я читаю книгу.".into(),
            from: None,
            to: Lang::Zh,
        },
        1000,
        &CancelFlag::new(),
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(r.text, direct.text);
    assert_eq!((r.from, r.to, r.detected), (Lang::Ru, Lang::Zh, true));
    assert_eq!(
        (r.model.as_str(), r.model_reason.as_str()),
        ("gen", "active")
    );
    assert_eq!(r.parts, direct.parts);
    let deltas: String = events
        .iter()
        .filter_map(|e| match e {
            StreamEvent::Delta(d) => Some(d.text.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(deltas, r.text);

    // The model stays loaded: no second load, no status events.
    let mut events = Vec::new();
    b.translate(
        &translate_req("Я читаю книгу.", Lang::Zh),
        &CancelFlag::new(),
        &mut |ev| events.push(ev),
    )
    .unwrap();
    assert_eq!(names(&events), ["meta", "delta", "delta"]);
    assert_eq!(loader.loads(), ["gen"]);
    assert_eq!(b.loaded_model().as_deref(), Some("gen"));
}

#[test]
fn explain_equals_service_with_dictionary_first() {
    let e = Env::new();
    e.install("gen");
    let loader = ScriptedLoader::new(script());
    let b = e.backend(&loader);
    let mut events = Vec::new();
    let r = b
        .explain(
            &explain_req("книгами"),
            &CancelFlag::new(),
            &mut |ev| events.push(ev),
        )
        .unwrap();
    assert_eq!(names(&events), ["dictionary", "meta", "loading", "loaded"]);
    let StreamEvent::Dictionary(d) = &events[0] else {
        panic!()
    };
    assert!(!d.entries.is_empty(), "the ru-en fixture has книга");

    let db = e.data.db();
    let dicts = dict_registry::open_enabled(&db, &e.data.paths, &[]).unwrap();
    let hits = lookup::lookup(&dicts, &LookupQuery::new("книгами"))
        .unwrap()
        .hits;
    let engine = ScriptedEngine::with_info(script(), "gen", 4096);
    let direct = service::explain(
        &engine,
        &ExplainRequest {
            word: "книгами".into(),
            context: None,
            lang: Lang::En,
            from: None,
        },
        &hits,
        &CancelFlag::new(),
    )
    .unwrap();
    assert_eq!(r.explanation, direct);
    assert_eq!(r.model_reason, "active");
    assert_eq!(explain::dictionary_hits(&hits), d.entries);
}

#[test]
fn language_rules_choose_and_reload_only_on_change() {
    let e = Env::new();
    e.install("gen");
    e.install("qwen");
    registry::set_language_rule(
        &e.data.db(),
        &e.data.paths,
        &e.config,
        Lang::Zh,
        Some("qwen"),
    )
    .unwrap();
    let loader = ScriptedLoader::new(script());
    let b = e.backend(&loader);
    let cancel = CancelFlag::new();
    let zh = b
        .translate(
            &translate_req("Я читаю книгу.", Lang::Zh),
            &cancel,
            &mut |_| {},
        )
        .unwrap();
    assert_eq!(
        (zh.model.as_str(), zh.model_reason.as_str()),
        ("qwen", "lang:zh")
    );
    b.translate(
        &translate_req("Я читаю книгу.", Lang::Zh),
        &cancel,
        &mut |_| {},
    )
    .unwrap();
    let en = b
        .translate(
            &translate_req("Я читаю книгу.", Lang::En),
            &cancel,
            &mut |_| {},
        )
        .unwrap();
    assert_eq!(
        (en.model.as_str(), en.model_reason.as_str()),
        ("gen", "active")
    );
    assert_eq!(loader.loads(), ["qwen", "gen"], "one model at a time");
}

#[test]
fn fallback_notes_reach_meta_and_result() {
    let e = Env::new();
    e.install("gen");
    let mut s = e.settings();
    s.model.by_language.insert(Lang::Zh, "gone".into());
    let loader = ScriptedLoader::new(script());
    let b = e.backend_with(&loader, s, empty_catalog(), LocalOptions::default());
    let mut meta_notes = Vec::new();
    let r = b
        .translate(
            &translate_req("Я читаю книгу.", Lang::Zh),
            &CancelFlag::new(),
            &mut |ev| {
                if let StreamEvent::Meta(m) = ev {
                    meta_notes = m.notes;
                }
            },
        )
        .unwrap();
    assert_eq!(r.model, "gen");
    assert_eq!(r.notes.len(), 1, "{:?}", r.notes);
    assert!(r.notes[0].contains("gone"), "{:?}", r.notes);
    assert_eq!(meta_notes, r.notes);
}

#[test]
fn idle_unload_releases_the_model_and_the_next_request_reloads() {
    let e = Env::new();
    e.install("gen");
    let mut s = e.settings();
    s.model.idle_unload_secs = 60;
    let loader = ScriptedLoader::new(script());
    let b = e.backend_with(&loader, s, empty_catalog(), LocalOptions::default());
    let cancel = CancelFlag::new();
    b.translate(
        &translate_req("Я читаю книгу.", Lang::Zh),
        &cancel,
        &mut |_| {},
    )
    .unwrap();
    b.unload_if_idle(Instant::now() + Duration::from_secs(30));
    assert_eq!(
        b.loaded_model().as_deref(),
        Some("gen"),
        "not idle long enough"
    );
    b.unload_if_idle(Instant::now() + Duration::from_secs(61));
    assert_eq!(b.loaded_model(), None);
    let mut events = Vec::new();
    b.translate(
        &translate_req("Я читаю книгу.", Lang::Zh),
        &cancel,
        &mut |ev| events.push(ev),
    )
    .unwrap();
    assert_eq!(names(&events)[..3], ["meta", "loading", "loaded"]);
    assert_eq!(loader.loads(), ["gen", "gen"]);

    // idle_unload_secs = 0 never unloads.
    let mut s = e.settings();
    s.model.idle_unload_secs = 0;
    let b = e.backend_with(&loader, s, empty_catalog(), LocalOptions::default());
    b.translate(
        &translate_req("Я читаю книгу.", Lang::Zh),
        &cancel,
        &mut |_| {},
    )
    .unwrap();
    b.unload_if_idle(Instant::now() + Duration::from_secs(1_000_000));
    assert_eq!(b.loaded_model().as_deref(), Some("gen"));
}

#[test]
fn memory_refusal_maps_to_memory_and_force_load_loads() {
    let e = Env::new();
    e.install("gen");
    let scratch = tempfile::tempdir().unwrap();
    let mut huge = publish_test_model(scratch.path(), "http://127.0.0.1:1", "gen", "1");
    huge.mem_required = u64::MAX / 4;
    let catalog = ModelCatalog::parse(&model_catalog_json(&[huge])).unwrap();
    let loader = ScriptedLoader::new(script());
    let b = e.backend_with(
        &loader,
        e.settings(),
        catalog.clone(),
        LocalOptions::default(),
    );
    let err = b
        .translate(
            &translate_req("Я читаю книгу.", Lang::Zh),
            &CancelFlag::new(),
            &mut |_| {},
        )
        .unwrap_err();
    assert!(matches!(err, LlmError::InsufficientMemory { .. }), "{err}");
    assert_eq!(api_error(&err).code, ErrorCode::Memory);
    assert!(loader.loads().is_empty());

    let forced = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = forced.clone();
    let options = LocalOptions {
        force_load: true,
        on_memory: Box::new(move |n| {
            seen.lock()
                .unwrap()
                .push(matches!(n, MemoryNotice::Forced { .. }));
            true
        }),
        ..LocalOptions::default()
    };
    let b = e.backend_with(&loader, e.settings(), catalog, options);
    b.translate(
        &translate_req("Я читаю книгу.", Lang::Zh),
        &CancelFlag::new(),
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(*forced.lock().unwrap(), [true]);
}

#[test]
fn no_model_is_model_needed() {
    let e = Env::new();
    let loader = ScriptedLoader::new(script());
    let b = e.backend(&loader);
    let err = b
        .translate(
            &translate_req("Я читаю книгу.", Lang::Zh),
            &CancelFlag::new(),
            &mut |_| {},
        )
        .unwrap_err();
    assert_eq!(api_error(&err).code, ErrorCode::ModelNeeded, "{err}");
}

#[test]
fn cancel_stops_within_one_chunk() {
    let e = Env::new();
    e.install("gen");
    let slow = Script {
        fallback: Some(ScriptedTurn::slow(&["a ", "b ", "c ", "d ", "e "], 100)),
        ..Script::default()
    };
    let loader = ScriptedLoader::new(slow);
    let b = e.backend(&loader);
    let cancel = CancelFlag::new();
    let mut deltas = 0;
    let started = Instant::now();
    let err = b
        .translate(
            &translate_req("Я читаю книгу.", Lang::Zh),
            &cancel,
            &mut |ev| {
                if let StreamEvent::Delta(_) = ev {
                    deltas += 1;
                    cancel.cancel();
                }
            },
        )
        .unwrap_err();
    assert!(matches!(err, LlmError::Cancelled), "{err}");
    assert_eq!(deltas, 1);
    assert!(started.elapsed() < Duration::from_millis(400));
}

#[test]
fn info_lists_models_with_roles_and_dictionaries() {
    let e = Env::new();
    e.install("gen");
    e.install("qwen");
    registry::set_language_rule(
        &e.data.db(),
        &e.data.paths,
        &e.config,
        Lang::Zh,
        Some("qwen"),
    )
    .unwrap();
    let b = e.backend(&ScriptedLoader::new(script()));
    let info = b.info().unwrap();
    assert_eq!(info.engine.kind, "local");
    let roles: Vec<(String, Vec<String>)> = info
        .models
        .iter()
        .map(|m| (m.id.clone(), m.roles.clone()))
        .collect();
    assert_eq!(
        roles,
        [
            (
                "gen".to_owned(),
                vec!["explain".to_owned(), "translate".to_owned()]
            ),
            ("qwen".to_owned(), vec!["lang:zh".to_owned()]),
        ]
    );
    assert_eq!(info.languages, Lang::ALL);
    assert_eq!(info.dictionaries.len(), 3);
    assert!(info.dictionaries.iter().all(|d| d.entries > 0));
    assert_eq!(
        info.operations
            .iter()
            .map(|o| o.as_str())
            .collect::<Vec<_>>(),
        [
            "lookup",
            "suggest",
            "translate",
            "explain",
            "write_check",
            "write_wordings",
            "write_sections",
            "phrase",
            "text_structure",
            "text_repair",
            "text_breaks"
        ]
    );
}

/// 008: one analysis loads the model for explanations once and reports every finished
/// request (specs/008-writing-assistant research R8, FR-022).
#[test]
fn write_analyze_events_and_model() {
    let env = Env::new();
    env.install("gen");
    let turns = [
        r#"{"action":"","main_message":"the printer is ready"}"#,
        r#"{"words":"","tone":"fits","reason":"Clear."}"#,
        "[]",
    ];
    let loader = ScriptedLoader::new(Script::turns(
        turns.iter().map(|t| ScriptedTurn::text(&[t])).collect(),
    ));
    let backend = env.backend(&loader);
    let req = CheckRequest {
        intent: Some(Intent::Email),
        ..CheckRequest::new("Hi all,\n\nthe printer is ready.\n\nRita")
    };
    let mut events = Vec::new();
    let (analysis, run) = backend
        .write_analyze(&req, &CancelFlag::new(), &mut |e| {
            let check = match &e {
                StreamEvent::Findings(f) => f.check.clone(),
                _ => String::new(),
            };
            events.push(format!("{}:{check}", e.name()));
        })
        .unwrap();
    assert_eq!(analysis.findings.len(), 1);
    assert_eq!((run.id.as_str(), run.reason.as_str()), ("gen", "active"));
    assert_eq!(events[0], "meta:");
    assert!(events[1].starts_with("status"));
    let findings: Vec<_> = events.iter().filter(|e| e.starts_with("f")).collect();
    assert_eq!(
        findings,
        [
            "findings:intent",
            "findings:parts",
            "findings:tone",
            "findings:grammar"
        ]
    );
    assert_eq!(loader.loads(), ["gen"]);

    // Too long a text loads nothing.
    let loader = ScriptedLoader::new(Script::default());
    let req = CheckRequest::new("We left. ".repeat(3_400));
    let e = env
        .backend(&loader)
        .write_analyze(&req, &CancelFlag::new(), &mut |_| {})
        .unwrap_err();
    assert_eq!(api_error(&e).code, ErrorCode::InvalidInput);
    assert!(loader.loads().is_empty());
}

/// 008 US3: the place is widened and checked before a model is loaded.
#[test]
fn write_wordings_result() {
    let env = Env::new();
    env.install("gen");
    let loader = ScriptedLoader::new(Script::turns(vec![ScriptedTurn::text(&[
        r#"{"wordings":["We use it."]}"#,
    ])]));
    let backend = env.backend(&loader);
    let mut req = WordingsRequest {
        text: "We utilize it. Bye.".into(),
        start: 3,
        end: 40,
        problem: None,
        needs_fact: false,
        format: None,
        audience: None,
        model: None,
        stream: false,
    };
    let run = |req: &WordingsRequest| backend.write_wordings(req, &CancelFlag::new(), &mut |_| {});
    assert_eq!(
        api_error(&run(&req).unwrap_err()).code,
        ErrorCode::InvalidInput
    );
    req.end = 10;
    req.problem = Some("x".repeat(301));
    assert_eq!(
        api_error(&run(&req).unwrap_err()).code,
        ErrorCode::InvalidInput
    );
    assert!(loader.loads().is_empty());
    req.problem = None;
    let r = run(&req).unwrap();
    assert_eq!(r.suggestions, ["We use it."]);
    assert_eq!(
        (r.place.start, r.place.end, r.place.quote.as_str()),
        (0, 14, "We utilize it.")
    );
    assert_eq!(
        (r.model.as_str(), r.model_reason.as_str()),
        ("gen", "active")
    );
}

/// 010 (FR-027, R12; T042, T053): a long check loads the model with the same context as a
/// short one and keeps it; `write_model` and `write_generate` ask the same loaded model.
#[test]
fn a_long_check_needs_no_bigger_context() {
    let env = Env::new();
    env.install("gen");
    let loader = ScriptedLoader::new(Script {
        fallback: Some(ScriptedTurn::text(&["[]"])),
        ..Script::default()
    });
    let backend = env.backend(&loader);
    assert!(backend.checks_in_steps());
    let (info, run) = backend
        .write_model(None, &CancelFlag::new(), &mut |_| {})
        .unwrap();
    assert_eq!(run.id, "gen");
    let short_ctx = info.n_ctx;
    assert!(short_ctx > 0);

    let mut text = String::from("# Report\n\n");
    for i in 0..40 {
        text.push_str(&format!("## Part {i}\n\n"));
        text.push_str(&"The team met and talked about the plan for the next weeks. ".repeat(6));
        text.push_str("\n\n");
    }
    assert!(text.chars().count() > 10_000);
    let req = CheckRequest {
        intent: Some(Intent::Report),
        only: Some(vec![offlinegloss_core::write::Category::Tone]),
        ..CheckRequest::new(text)
    };
    backend
        .write_analyze(&req, &CancelFlag::new(), &mut |_| {})
        .unwrap();
    let req = offlinegloss_core::llm::GenRequest {
        max_tokens: 8,
        ..loader.requests()[0].clone()
    };
    let out = backend
        .write_generate("gen", &req, &CancelFlag::new(), &mut |_| {})
        .unwrap();
    assert_eq!(out.text, "[]");
    assert_eq!(
        loader.loads(),
        ["gen"],
        "loaded once, with n_ctx {short_ctx}"
    );
}
