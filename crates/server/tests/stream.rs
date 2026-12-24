//! 003 T016: streamed translate and explain over SSE (research R4).

mod common;

use axum::http::{StatusCode, header};
use common::*;
use offlinegloss_core::test_util::llm::WRITE_TEXT;
use serde_json::json;

fn translate(stream: bool) -> axum::http::Request<axum::body::Body> {
    post(
        "/v1/translate",
        &json!({"text": "Я читаю книгу.", "to": "zh", "stream": stream}),
    )
}

#[tokio::test]
async fn translate_stream_meta_status_delta_done() {
    let e = Env::new(script());
    let router = e.router();
    let r = send(&router, translate(true)).await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(
        r.headers[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .starts_with("text/event-stream")
    );
    // Framing: `event:` then `data:` with one JSON object, blocks separated by a blank line.
    assert!(
        r.text().contains("event: meta\ndata: {\"model\":\"gen\""),
        "{}",
        r.text()
    );
    let ev = r.events();
    assert_eq!(event_names(&ev), ["meta", "status", "delta", "done"]);
    assert_eq!(ev[0].1["model"], "gen");
    assert_eq!(ev[0].1["detected_from"], "ru");
    assert_eq!(ev[0].1["notes"], json!([]));
    let statuses: Vec<_> = ev.iter().filter(|(n, _)| n == "status").collect();
    assert_eq!(statuses[0].1["state"], "loading");
    assert_eq!(statuses.last().unwrap().1["state"], "loaded");
    let deltas: String = ev
        .iter()
        .filter(|(n, _)| n == "delta")
        .map(|(_, d)| d["text"].as_str().unwrap())
        .collect();
    assert_eq!(deltas, "我在读书。");
    let done = &ev.last().unwrap().1;
    assert_eq!(done["text"], "我在读书。");
    assert_eq!(done["from"], "ru");
    assert_eq!(done["model"], "gen");

    // The model stays loaded: no status events the second time.
    let ev = send(&router, translate(true)).await.events();
    assert_eq!(event_names(&ev), ["meta", "delta", "done"]);
}

#[tokio::test]
async fn done_equals_the_non_streaming_response() {
    let e = Env::new(script());
    let router = e.router();
    let mut plain = send(&router, translate(false)).await.json();
    let mut done = send(&router, translate(true))
        .await
        .events()
        .pop()
        .unwrap()
        .1;
    plain["ms"] = json!(0);
    done["ms"] = json!(0);
    assert_eq!(plain, done);
}

#[tokio::test]
async fn accept_event_stream_equals_stream_true() {
    let e = Env::new(script());
    let router = e.router();
    let mut req = translate(false);
    req.headers_mut().insert(
        header::ACCEPT,
        "application/json, text/event-stream;q=0.9".parse().unwrap(),
    );
    let r = send(&router, req).await;
    assert!(
        r.headers[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .starts_with("text/event-stream")
    );
    assert_eq!(
        event_names(&r.events()),
        ["meta", "status", "delta", "done"]
    );
}

#[tokio::test]
async fn explain_stream_dictionary_meta_status_done() {
    let e = Env::new(script());
    let r = send(
        &e.router(),
        post(
            "/v1/explain",
            &json!({"word": "книгами", "lang": "en", "stream": true}),
        ),
    )
    .await;
    let ev = r.events();
    assert_eq!(event_names(&ev), ["dictionary", "meta", "status", "done"]);
    assert_eq!(ev[0].1["entries"][0]["dict_id"], "test-ru-en");
    let done = &ev.last().unwrap().1;
    assert_eq!(done["explanation"]["lemma"], "книга");
    assert_eq!(done["backed_by_dictionary"], true);
}

#[tokio::test]
async fn error_is_the_last_event() {
    let e = Env::without_model(script());
    let router = e.router();
    let ev = send(&router, translate(true)).await.events();
    assert_eq!(event_names(&ev), ["error"]);
    assert_eq!(ev[0].1["code"], "model_needed");
    assert!(ev[0].1["message"].as_str().unwrap().contains("model"));

    // explain: the dictionary entries come first, then the error.
    let ev = send(
        &router,
        post("/v1/explain", &json!({"word": "книгами", "stream": true})),
    )
    .await
    .events();
    assert_eq!(event_names(&ev), ["dictionary", "error"]);
    assert_eq!(ev[1].1["code"], "model_needed");
}

#[tokio::test]
async fn bad_input_is_a_plain_400_before_any_stream() {
    let e = Env::new(script());
    let r = send(
        &e.router(),
        post(
            "/v1/translate",
            &json!({"text": "", "to": "zh", "stream": true}),
        ),
    )
    .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    assert_eq!(r.code(), "invalid_input");
}

#[tokio::test]
async fn a_finished_stream_is_logged_once_with_the_model() {
    let e = Env::new(script());
    send(&e.router(), translate(true)).await;
    let lines = e.log_lines();
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].contains(" translate 200 ") && lines[0].ends_with(" gen"),
        "{lines:?}"
    );
}

// ------------------------------------------------------------------ 008: writing check

fn check(parts: serde_json::Value) -> axum::http::Request<axum::body::Body> {
    post(
        "/v1/write/check",
        &json!({"text": WRITE_TEXT, "parts": parts, "stream": true}),
    )
}

#[tokio::test]
async fn write_check_stream_starts_with_the_rules() {
    let e = Env::new(write_script());
    let router = e.router();
    let ev = send(&router, check(json!(["rules", "model"])))
        .await
        .events();
    let model = [
        "meta",
        "status",
        "findings:intent",
        "findings:parts",
        "findings:tone",
        "findings:grammar",
        "done",
    ];
    let names = check_events(&ev);
    assert_eq!(names[0], "findings:rules");
    assert_eq!(names[1..], model);
    assert!(ev[0].1["summary"]["sentences"].is_u64());
    let done = &ev.last().unwrap().1;
    // The events together have every finding once, in the order of the result.
    let sent: Vec<_> = ev
        .iter()
        .filter(|(n, _)| n == "findings")
        .flat_map(|(_, d)| d["findings"].as_array().unwrap().clone())
        .collect();
    assert_eq!(done["findings"], json!(sent));
    let mut plain = send(
        &router,
        post(
            "/v1/write/check",
            &json!({"text": WRITE_TEXT, "parts": ["rules", "model"]}),
        ),
    )
    .await
    .json();
    plain["model"]["ms"] = done["model"]["ms"].clone();
    assert_eq!(&plain, done);

    // The model is loaded now, and the rules were not asked for.
    let ev = send(&router, check(json!(["model"]))).await.events();
    assert_eq!(check_events(&ev)[..2], ["meta", "findings:intent"]);
    let ev = send(&router, check(json!(["rules"]))).await.events();
    assert_eq!(check_events(&ev), ["findings:rules", "done"]);
    assert_eq!(e.log_lines().len(), 4, "{:?}", e.log_lines());
}

#[tokio::test]
async fn write_check_stream_without_a_model() {
    let e = Env::without_model(script());
    let router = e.router();
    let ev = send(&router, check(json!(["rules", "model"])))
        .await
        .events();
    assert_eq!(check_events(&ev), ["findings:rules", "done"]);
    assert_eq!(ev[1].1["model"]["error"]["code"], "model_needed");
    let ev = send(&router, check(json!(["model"]))).await.events();
    assert_eq!(check_events(&ev), ["error"]);
}

#[tokio::test]
async fn wordings_stream() {
    let e = Env::new(write_script());
    let body = json!({"text": WRITE_TEXT, "start": 13, "end": 20, "stream": true});
    let ev = send(&e.router(), post("/v1/write/wordings", &body))
        .await
        .events();
    assert_eq!(event_names(&ev), ["meta", "status", "done"]);
    assert_eq!(
        ev.last().unwrap().1["suggestions"][0],
        "We use the new contract."
    );
}

/// 010 US1/US4: a long text streams `plan` once after `intent`, then a `progress` after each
/// request, counting up to the plan's number; the result equals the one without streaming.
#[tokio::test]
async fn a_long_check_streams_its_plan_and_progress() {
    let e = Env::new(write_script());
    let router = e.router();
    let mut text = String::from("# Notes\n\n");
    for i in 0..60 {
        text.push_str(&format!(
            "## Part {i}\n\nCould you please check it? We left early on day {i}. "
        ));
        text.push_str(&"The team met and talked about the plan for the next weeks. ".repeat(4));
        text.push_str("\n\n");
    }
    assert!((10_000..30_000).contains(&text.chars().count()));
    let body = json!({"text": text, "parts": ["model"], "only": ["tone"], "intent": "request"});
    let mut streamed = body.clone();
    streamed["stream"] = json!(true);
    let ev = send(&router, post("/v1/write/check", &streamed))
        .await
        .events();
    let names: Vec<&str> = ev.iter().map(|(n, _)| n.as_str()).collect();
    let plan = names.iter().position(|n| *n == "plan").expect("a plan");
    assert_eq!(names.iter().filter(|n| **n == "plan").count(), 1);
    let requests = ev[plan].1["requests"].as_u64().unwrap();
    assert!(requests > 3, "{:?}", ev[plan].1);
    assert_eq!(ev[plan].1["checks"], json!(["tone"]));
    let done: Vec<u64> = ev
        .iter()
        .filter(|(n, _)| n == "progress")
        .map(|(_, d)| d["done"].as_u64().unwrap())
        .collect();
    assert_eq!(done, (1..=requests).collect::<Vec<_>>());
    assert!(names[..plan].iter().all(|n| *n != "progress"));
    let last = &ev.last().unwrap().1;
    let mut plain = send(&router, post("/v1/write/check", &body)).await.json();
    plain["model"]["ms"] = last["model"]["ms"].clone();
    assert_eq!(&plain, last);
    assert!(last["summary"]["sections"].as_array().unwrap().len() > 50);
}

// ------------------------------------------------------------------ 009: phrase finder

fn phrase(parts: serde_json::Value) -> axum::http::Request<axum::body::Body> {
    post(
        "/v1/phrase",
        &json!({"query": "issue", "sentence": PHRASE_SENTENCE, "parts": parts, "stream": true}),
    )
}

#[tokio::test]
async fn phrase_stream_starts_with_the_offline_results() {
    let e = Env::with_phrases(phrase_script(), true);
    let router = e.router();
    let ev = send(&router, phrase(json!(["offline", "model"])))
        .await
        .events();
    assert_eq!(event_names(&ev), ["phrases", "meta", "status", "done"]);
    assert_eq!(ev[0].1["groups"][0]["kind"], "synonym");
    let done = &ev.last().unwrap().1;
    assert_eq!(done["groups"][0], ev[0].1["groups"][0]);
    let mut plain = send(
        &router,
        post(
            "/v1/phrase",
            &json!({"query": "issue", "sentence": PHRASE_SENTENCE, "parts": ["offline", "model"]}),
        ),
    )
    .await
    .json();
    plain["model"]["ms"] = done["model"]["ms"].clone();
    assert_eq!(&plain, done);

    // The model is loaded now; the offline part was not asked for, or only it.
    let ev = send(&router, phrase(json!(["model"]))).await.events();
    assert_eq!(event_names(&ev), ["meta", "done"]);
    let ev = send(&router, phrase(json!(["offline"]))).await.events();
    assert_eq!(event_names(&ev), ["phrases", "done"]);
    assert_eq!(e.log_lines().len(), 4, "{:?}", e.log_lines());
}

#[tokio::test]
async fn phrase_stream_without_a_model() {
    let e = Env::with_phrases(phrase_script(), false);
    let router = e.router();
    let ev = send(&router, phrase(json!(["offline", "model"])))
        .await
        .events();
    assert_eq!(event_names(&ev), ["phrases", "done"]);
    assert_eq!(ev[1].1["model"]["error"]["code"], "model_needed");
    let ev = send(&router, phrase(json!(["model"]))).await.events();
    assert_eq!(event_names(&ev), ["error"]);
}
