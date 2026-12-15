//! 003 T016: streamed translate and explain over SSE (research R4).

mod common;

use axum::http::{StatusCode, header};
use common::*;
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
