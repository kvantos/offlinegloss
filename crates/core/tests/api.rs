//! 003 T004: API v1 wire types (data-model.md §3 ApiError.code, §3 Operation; research R5)
//! against the examples in specs/003-home-server/contracts/http-api.md.

use offlinegloss_core::CoreError;
use offlinegloss_core::api::*;
use offlinegloss_core::lang::Lang;
use offlinegloss_core::llm::LlmError;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

/// Reads `v` as `T` and writes it back: the same JSON.
fn round_trip<T: Serialize + DeserializeOwned>(v: Value) -> T {
    let t: T = serde_json::from_value(v.clone()).unwrap();
    assert_eq!(serde_json::to_value(&t).unwrap(), v);
    t
}

#[test]
fn health_and_info_examples() {
    let h: Health =
        round_trip(json!({ "status": "ok", "server_version": "0.1.0", "api_version": 1 }));
    assert_eq!(h.api_version, API_VERSION);

    let info: ServerInfo = round_trip(json!({
      "server_version": "0.1.0", "api_version": 1,
      "engine": { "kind": "local" },
      "models": [
        { "id": "gemma-4-e2b-q4km", "name": "Gemma 4 E2B (4-bit)", "kind": "general",
          "roles": ["explain", "translate"] },
        { "id": "qwen3.5-4b-q4km", "name": "Qwen3.5 4B (4-bit)", "kind": "general",
          "roles": ["lang:zh"] }
      ],
      "languages": ["zh", "en", "ru"],
      "dictionaries": [
        { "id": "cc-cedict", "name": "CC-CEDICT Chinese–English", "langs": ["zh", "en"],
          "license": "CC BY-SA 4.0", "entries": 125552 }
      ],
      "operations": ["lookup", "suggest", "translate", "explain"]
    }));
    assert_eq!(info.backend.operations, Operation::ALL[..4]);

    let ollama: EngineInfo = round_trip(json!({"kind": "ollama", "url": "http://127.0.0.1:11434"}));
    assert_eq!(ollama.url.as_deref(), Some("http://127.0.0.1:11434"));
}

#[test]
fn translate_examples() {
    let req: TranslateApiRequest = round_trip(json!(
        { "text": "Я читаю книгу.", "to": "zh", "from": "ru", "model": null, "stream": false }
    ));
    assert_eq!(req.to, Some(Lang::Zh));
    // Only `text` is required.
    let min: TranslateApiRequest = serde_json::from_value(json!({"text": "x"})).unwrap();
    assert_eq!(
        (min.to, min.from, min.model, min.stream),
        (None, None, None, false)
    );

    let r: TranslateResult = round_trip(json!(
        { "text": "我在读书。", "from": "ru", "to": "zh", "detected": true,
          "model": "qwen3.5-4b-q4km", "model_reason": "lang:zh", "notes": [], "parts": 1,
          "ms": 1840 }
    ));
    assert_eq!(r.model_reason, "lang:zh");
}

#[test]
fn explain_examples() {
    let req: ExplainApiRequest = round_trip(json!(
        { "word": "книгами", "context": "Он пришёл домой с книгами.", "lang": "en",
          "from": null, "model": null, "stream": false }
    ));
    assert_eq!(req.lang, Some(Lang::En));

    let r: ExplainResult = round_trip(json!({
        "word": "книгами", "context": "Он пришёл домой с книгами.", "lang": "en", "from": "ru",
        "model": "gemma-4-e2b-q4km", "model_reason": "active", "notes": [],
        "dictionary": [], "backed_by_dictionary": false,
        "explanation": { "structured": true, "lemma": "книга", "pos": "noun",
                         "pronunciation": null, "meaning_in_context": "with books",
                         "senses": ["book"], "examples": [], "notes": null }
    }));
    assert_eq!(r.explanation.model_id, "gemma-4-e2b-q4km");
    let _: ExplainResult = round_trip(json!({
        "word": "x", "context": null, "lang": "en", "from": "ru", "model": "m",
        "model_reason": "explicit", "notes": ["n"], "dictionary": [],
        "backed_by_dictionary": false,
        "explanation": { "structured": false, "text": "free text" }
    }));
}

#[test]
fn stream_events_by_name() {
    let cases = [
        (
            "status",
            json!({"state": "loading", "model": "m", "progress": 0.5}),
        ),
        ("status", json!({"state": "loaded", "model": "m"})),
        (
            "meta",
            json!({"model": "m", "model_reason": "lang:zh", "notes": [], "detected_from": "ru"}),
        ),
        ("dictionary", json!({"entries": []})),
        ("delta", json!({"text": "我在"})),
    ];
    for (name, data) in cases {
        let e = StreamEvent::parse(name, &data.to_string()).unwrap();
        assert_eq!(e.name(), name);
        assert_eq!(serde_json::from_str::<Value>(&e.data()).unwrap(), data);
    }
    // Unknown events and states of a newer server are ignored, not errors.
    assert_eq!(StreamEvent::parse("thinking", "{}"), None);
    let Some(StreamEvent::Status(s)) =
        StreamEvent::parse("status", r#"{"state":"warming","model":"m"}"#)
    else {
        panic!()
    };
    assert_eq!(s.state, LoadState::Other);
}

#[test]
fn unknown_fields_codes_and_operations_are_read() {
    // A newer server's extra fields (additive rule, FR-014).
    let r: TranslateResult = serde_json::from_value(json!({
        "text": "t", "from": "ru", "to": "zh", "detected": false, "model": "m",
        "model_reason": "active", "parts": 1, "ms": 1, "tokens": 12, "cached": true
    }))
    .unwrap();
    assert!(r.notes.is_empty());
    let ops: Vec<Operation> =
        serde_json::from_value(json!(["lookup", "future_thing", "explain"])).unwrap();
    assert_eq!(
        ops,
        [Operation::Lookup, Operation::Other, Operation::Explain]
    );

    let e: ErrorBody = serde_json::from_value(json!(
        {"error": {"code": "quota_exceeded", "message": "m", "extra": 1}}
    ))
    .unwrap();
    assert_eq!(e.error.code, ErrorCode::Internal);
}

#[test]
fn error_body_and_codes() {
    let busy: ErrorBody = round_trip(json!({ "error": {
        "code": "busy",
        "message": "the model is busy with another request; try again in 5 seconds",
        "retry_after": 5
    }}));
    assert_eq!(busy.error.code.http_status(), 503);
    for (code, status) in [
        ("invalid_input", 400),
        ("unauthorized", 401),
        ("forbidden", 403),
        ("not_found", 404),
        ("payload_too_large", 413),
        ("model_needed", 503),
        ("engine_unavailable", 503),
        ("memory", 503),
        ("busy", 503),
        ("cancelled", 499),
        ("internal", 500),
    ] {
        let c: ErrorCode = serde_json::from_value(json!(code)).unwrap();
        assert_eq!((c.as_str(), c.http_status()), (code, status));
        assert_eq!(serde_json::to_value(c).unwrap(), json!(code));
    }
}

#[test]
fn core_errors_map_to_stable_codes() {
    let cases: Vec<(LlmError, ErrorCode)> = vec![
        (LlmError::ModelNeeded("x".into()), ErrorCode::ModelNeeded),
        (
            LlmError::InsufficientMemory {
                need: 2,
                available: 1,
                hint: None,
            },
            ErrorCode::Memory,
        ),
        (
            LlmError::EngineUnavailable("x".into()),
            ErrorCode::EngineUnavailable,
        ),
        (LlmError::Cancelled, ErrorCode::Cancelled),
        (LlmError::ModelLoad("x".into()), ErrorCode::Internal),
        (LlmError::Engine("x".into()), ErrorCode::Internal),
        (
            LlmError::InvalidOutput { raw: "x".into() },
            ErrorCode::Internal,
        ),
        (
            CoreError::InvalidInput("x".into()).into(),
            ErrorCode::InvalidInput,
        ),
        (
            CoreError::Config("x".into()).into(),
            ErrorCode::InvalidInput,
        ),
        (CoreError::NotFound("x".into()).into(), ErrorCode::NotFound),
        (CoreError::Cancelled.into(), ErrorCode::Cancelled),
        (CoreError::Integrity("x".into()).into(), ErrorCode::Internal),
        (
            LlmError::Api(ApiError::new(ErrorCode::Busy, "busy")),
            ErrorCode::Busy,
        ),
    ];
    for (e, code) in cases {
        assert_eq!(api_error(&e).code, code, "{e:?}");
    }
    // Remote errors keep their retry time; CLI codes follow the API code.
    let mut busy = ApiError::new(ErrorCode::Busy, "busy");
    busy.retry_after = Some(5);
    let e = LlmError::Api(busy.clone());
    assert_eq!(api_error(&e), busy);
    assert_eq!(e.code(), "busy");
    assert_eq!(
        LlmError::EngineUnavailable("x".into()).code(),
        "engine_unavailable"
    );
}

/// 008: the `findings` event (specs/008-writing-assistant contracts/http-api.md).
#[test]
fn findings_event() {
    let data = json!({"check": "parts", "findings": [
        { "id": "m1", "category": "missing_part", "rule": "by_when", "origin": "model",
          "priority": "high", "places": [], "reason": "No date.",
          "suggestions": ["by [day, time, time zone]"] } ],
      "main_message": { "quote": "Send it.", "start": 0, "end": 8, "early": true }});
    let ev = StreamEvent::parse("findings", &data.to_string()).unwrap();
    assert_eq!(ev.name(), "findings");
    assert_eq!(serde_json::from_str::<Value>(&ev.data()).unwrap(), data);
}

/// 008: findings of a kind this version does not know do not make an answer unreadable.
#[test]
fn unknown_categories_of_a_newer_server_are_left_out() {
    use offlinegloss_core::write::{Category, CheckRequest, CheckResult, Speller, check_rules};
    let req = CheckRequest::new("We utilize it.");
    let r = check_rules(&req, &Default::default(), &Speller::default()).unwrap();
    let mut v = serde_json::to_value(&r).unwrap();
    let mut new = v["findings"][0].clone();
    new["category"] = "rhythm".into();
    v["findings"].as_array_mut().unwrap().push(new);
    v["summary"]["by_category"]["rhythm"] = 1.into();
    let back: CheckResult = serde_json::from_value(v.clone()).unwrap();
    assert_eq!(back, r);
    assert_eq!(back.findings[0].category, Category::SimplerWord);
    let event = serde_json::json!({"check": "rules", "findings": v["findings"]});
    let Some(StreamEvent::Findings(f)) = StreamEvent::parse("findings", &event.to_string()) else {
        panic!("not read");
    };
    assert_eq!(f.findings, r.findings);
}
