//! 003 T017: the generation worker on a real socket (research R3; data-model.md §1
//! server.queue_wait_secs, §4 Generation worker; SC-004, SC-005, FR-009).

mod common;

use std::time::{Duration, Instant};

use common::*;
use offlinegloss_core::test_util::llm::{Script, ScriptedRule, ScriptedTurn, WRITE_TEXT};
use offlinegloss_server::WorkerConfig;
use serde_json::json;

const SLOW: &str = "Медленно читаю очень длинную книгу.";

/// Texts with "Медленно" take 200 × 25 ms = 5 s; everything else is quick.
fn slow_rule_script() -> Script {
    let chunks: Vec<&str> = std::iter::repeat_n("字", 200).collect();
    let mut s = script();
    s.rules.push(ScriptedRule {
        contains: "Медленно".into(),
        seq2seq: false,
        turn: ScriptedTurn::slow(&chunks, 25),
    });
    s
}

fn waits(queue_wait_ms: u64) -> WorkerConfig {
    WorkerConfig {
        queue_wait: Duration::from_millis(queue_wait_ms),
        poll: Duration::from_millis(50),
    }
}

fn body(text: &str, stream: bool) -> serde_json::Value {
    json!({"text": text, "to": "zh", "from": "ru", "stream": stream})
}

/// Starts a streamed translation and returns once its first `delta` arrived.
async fn start_stream(s: &Running, text: &str) -> reqwest::Response {
    let mut res = Running::client()
        .post(s.url("/v1/translate"))
        .json(&body(text, true))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    let mut seen = String::new();
    while !seen.contains("event: delta") {
        let chunk = tokio::time::timeout(Duration::from_secs(5), res.chunk())
            .await
            .expect("first delta in time")
            .unwrap()
            .expect("stream open");
        seen.push_str(&String::from_utf8_lossy(&chunk));
    }
    res
}

/// A quick non-streamed translation; its time is how long the model was busy.
async fn quick_translate(s: &Running) -> (reqwest::StatusCode, Duration) {
    let t = Instant::now();
    let r = Running::client()
        .post(s.url("/v1/translate"))
        .json(&body("Я читаю книгу.", false))
        .send()
        .await
        .unwrap();
    (r.status(), t.elapsed())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn second_generation_waits_then_runs() {
    let e = Env::new(script());
    let s = e.spawn(waits(10_000)).await;
    let first = tokio::spawn({
        let url = s.url("/v1/translate");
        async move {
            Running::client()
                .post(url)
                .json(&body("Я читаю книгу.", false))
                .send()
                .await
                .unwrap()
                .status()
        }
    });
    let (second, _) = quick_translate(&s).await;
    assert_eq!(first.await.unwrap(), 200);
    assert_eq!(second, 200);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn busy_with_retry_after_after_the_queue_wait() {
    let e = Env::new(slow_rule_script());
    let s = e.spawn(waits(1_000)).await;
    let _running = start_stream(&s, SLOW).await;
    let t = Instant::now();
    let r = Running::client()
        .post(s.url("/v1/translate"))
        .json(&body("Я читаю книгу.", false))
        .send()
        .await
        .unwrap();
    let waited = t.elapsed();
    assert_eq!(r.status(), 503);
    assert_eq!(r.headers()["retry-after"], "5");
    let v: serde_json::Value = r.json().await.unwrap();
    assert_eq!(v["error"]["code"], "busy");
    assert!(
        waited >= Duration::from_millis(900) && waited < Duration::from_secs(3),
        "{waited:?}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn lookups_are_answered_while_a_generation_runs() {
    let e = Env::new(slow_rule_script());
    let s = e.spawn(waits(10_000)).await;
    let _running = start_stream(&s, SLOW).await;
    for path in [
        "/v1/dict/lookup?q=%D0%BA%D0%BD%D0%B8%D0%B3%D0%B0",
        "/v1/dict/suggest?q=%D0%BA%D0%BD%D0%B8",
        "/v1/info",
        "/v1/health",
    ] {
        let t = Instant::now();
        let r = Running::client().get(s.url(path)).send().await.unwrap();
        assert_eq!(r.status(), 200, "{path}");
        let took = t.elapsed();
        assert!(took < Duration::from_millis(500), "{path}: {took:?}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn closing_a_stream_stops_the_generation_within_a_second() {
    let e = Env::new(slow_rule_script());
    let s = e.spawn(waits(10_000)).await;
    for i in 0..20 {
        let res = start_stream(&s, SLOW).await;
        let t = Instant::now();
        drop(res);
        let (status, _) = quick_translate(&s).await;
        let took = t.elapsed();
        assert_eq!(status, 200, "round {i}");
        assert!(took < Duration::from_secs(1), "round {i}: {took:?}");
    }
    let cancelled = e
        .log_lines()
        .iter()
        .filter(|l| l.contains(" translate 499 "))
        .count();
    assert_eq!(cancelled, 20, "{:?}", e.log_lines());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn leaving_a_plain_request_stops_the_generation() {
    let e = Env::new(slow_rule_script());
    let s = e.spawn(waits(10_000)).await;
    // Load the model first, so the slow request is generating when the client leaves.
    quick_translate(&s).await;
    let gone = Running::client()
        .post(s.url("/v1/translate"))
        .json(&body(SLOW, false))
        .timeout(Duration::from_millis(300))
        .send()
        .await;
    assert!(gone.unwrap_err().is_timeout());
    let t = Instant::now();
    let (status, _) = quick_translate(&s).await;
    assert_eq!(status, 200);
    assert!(t.elapsed() < Duration::from_secs(1), "{:?}", t.elapsed());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_queued_request_whose_client_left_never_starts() {
    let e = Env::new(slow_rule_script());
    let s = e.spawn(waits(10_000)).await;
    let running = start_stream(&s, SLOW).await;
    let queued = Running::client()
        .post(s.url("/v1/translate"))
        .json(&body("Никогда не начнётся.", false))
        .timeout(Duration::from_millis(300))
        .send()
        .await;
    assert!(queued.unwrap_err().is_timeout());
    drop(running);
    // The next request runs, the one that left does not.
    assert_eq!(quick_translate(&s).await.0, 200);
    let texts: Vec<String> = e
        .loader
        .requests()
        .iter()
        .map(|r| format!("{:?}", r.input))
        .collect();
    assert!(
        texts.iter().any(|t| t.contains("Я читаю книгу.")),
        "{texts:?}"
    );
    assert!(!texts.iter().any(|t| t.contains("Никогда")), "{texts:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn idle_model_is_unloaded_and_reloaded_with_status() {
    let e = Env::new(script());
    e.set(|s| s.model.idle_unload_secs = 1);
    let s = e.spawn(waits(10_000)).await;
    assert_eq!(quick_translate(&s).await.0, 200);
    assert_eq!(e.loader.loads().len(), 1);
    // Used again before the limit: stays loaded.
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(quick_translate(&s).await.0, 200);
    assert_eq!(e.loader.loads().len(), 1);
    tokio::time::sleep(Duration::from_millis(1_400)).await;
    let text = Running::client()
        .post(s.url("/v1/translate"))
        .json(&body("Я читаю книгу.", true))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert_eq!(e.loader.loads().len(), 2);
    assert_eq!(
        event_names(&parse_sse(&text)),
        ["meta", "status", "delta", "done"]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn shutdown_ends_a_stream_with_an_error_event_and_returns() {
    let e = Env::new(slow_rule_script());
    let mut s = e.spawn(waits(10_000)).await;
    let mut res = start_stream(&s, SLOW).await;
    let t = Instant::now();
    s.stop.take().unwrap().send(()).unwrap();
    let mut rest = String::new();
    while let Ok(Some(chunk)) = res.chunk().await {
        rest.push_str(&String::from_utf8_lossy(&chunk));
    }
    let ev = parse_sse(&rest);
    let (name, data) = ev.last().expect("events after the stop");
    assert_eq!(name, "error", "{rest}");
    assert_eq!(data["code"], "engine_unavailable");
    assert!(data["message"].as_str().unwrap().contains("shutting down"));
    tokio::time::timeout(Duration::from_secs(4), s.task)
        .await
        .expect("run() returns within a few seconds")
        .unwrap();
    assert!(t.elapsed() < Duration::from_secs(4));
    // Nothing listens any more.
    let r = Running::client()
        .get(format!("{}/v1/health", s.base))
        .timeout(Duration::from_secs(1))
        .send()
        .await;
    assert!(r.is_err());
}

// ------------------------------------------------------------------ 008: writing check

/// Starts a streamed check and returns once `until` arrived.
async fn start_check(s: &Running, parts: serde_json::Value, until: &str) -> reqwest::Response {
    let mut res = Running::client()
        .post(s.url("/v1/write/check"))
        .json(&json!({"text": WRITE_TEXT, "parts": parts, "stream": true}))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    let mut seen = String::new();
    while !seen.contains(until) {
        let chunk = tokio::time::timeout(Duration::from_secs(5), res.chunk())
            .await
            .expect("in time")
            .unwrap()
            .expect("stream open");
        seen.push_str(&String::from_utf8_lossy(&chunk));
    }
    res
}

/// FR-035: the rules do not wait for a running generation, not even in a check that also
/// asks the model.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn rules_are_checked_while_a_generation_runs() {
    let e = Env::new(slow_rule_script());
    let s = e.spawn(waits(1_000)).await;
    let _running = start_stream(&s, SLOW).await;
    let t = Instant::now();
    let r = Running::client()
        .post(s.url("/v1/write/check"))
        .json(&json!({"text": WRITE_TEXT}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    start_check(&s, json!(["rules", "model"]), "\"check\":\"rules\"").await;
    assert!(
        t.elapsed() < Duration::from_millis(900),
        "{:?}",
        t.elapsed()
    );

    // Nobody free within the queue wait: `busy` is part of the result, or the answer when
    // only the model was asked.
    let ask = |parts: serde_json::Value| {
        Running::client()
            .post(s.url("/v1/write/check"))
            .json(&json!({"text": WRITE_TEXT, "parts": parts, "stream": parts.as_array().unwrap().len() == 1}))
            .send()
    };
    let r = ask(json!(["rules", "model"])).await.unwrap();
    assert_eq!(r.status(), 200);
    let v: serde_json::Value = r.json().await.unwrap();
    assert_eq!(v["model"]["error"]["code"], "busy");
    let r = ask(json!(["model"])).await.unwrap();
    assert_eq!(r.status(), 503);
    assert_eq!(r.headers()["retry-after"], "5");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn leaving_stops_all_requests_of_an_analysis() {
    let e = Env::new(slow_write_script());
    let s = e.spawn(waits(10_000)).await;
    for parts in [json!(["model"]), json!(["rules", "model"])] {
        let res = start_check(&s, parts.clone(), "\"check\":\"tone\"").await;
        let t = Instant::now();
        drop(res);
        let (status, _) = quick_translate(&s).await;
        assert_eq!(status, 200);
        assert!(
            t.elapsed() < Duration::from_secs(2),
            "{parts}: {:?}",
            t.elapsed()
        );
    }
    let log = e.log_lines();
    let left = log
        .iter()
        .filter(|l| l.contains(" write_check 499 "))
        .count();
    assert_eq!(left, 2, "{log:?}");
}

/// A client that leaves while its job is handed to the worker cancels it too: the future of
/// `submit` is dropped before there is a handle.
#[test]
fn leaving_while_the_job_is_handed_over_cancels_it() {
    use offlinegloss_server::worker::JobRequest;
    let e = Env::new(slow_rule_script());
    let job = |text: &str| {
        JobRequest::Translate(serde_json::from_value(body(text, false)).expect("a request"))
    };
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .max_blocking_threads(1)
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let worker = offlinegloss_server::Worker::start(e.backend(), waits(10_000));
        // The only blocking thread is taken, so handing over waits.
        let (free, taken) = std::sync::mpsc::channel::<()>();
        let blocker = tokio::task::spawn_blocking(move || taken.recv());
        {
            let submit = worker.submit(job(SLOW));
            tokio::pin!(submit);
            let early = tokio::time::timeout(Duration::from_millis(50), submit.as_mut()).await;
            assert!(early.is_err(), "the job is still being handed over");
        }
        free.send(()).unwrap();
        blocker.await.unwrap().unwrap();
        let t = Instant::now();
        let quick = worker.submit(job("Я читаю книгу.")).await.unwrap();
        quick.finish(|_| {}).await.unwrap();
        assert!(t.elapsed() < Duration::from_secs(2), "{:?}", t.elapsed());
    });
}

/// 010 US4 (FR-023, SC-008): a request that arrives during a writing check runs after the
/// check's current request, not after the whole check, and gets no `busy` while it waits
/// behind a check request, even past `queue_wait`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn others_take_turns_with_a_writing_check() {
    use offlinegloss_core::test_util::llm::{ScriptedTurn, WRITE_ANSWERS};
    let mut script = common::write_script();
    for r in &mut script.rules {
        // Tone and grammar take 1.5 s each.
        if r.contains == WRITE_ANSWERS[2].0 || r.contains == WRITE_ANSWERS[3].0 {
            let answer = if r.contains == WRITE_ANSWERS[2].0 {
                WRITE_ANSWERS[2].1
            } else {
                WRITE_ANSWERS[3].1
            };
            let mut parts = vec![" "; 59];
            parts.push(answer);
            r.turn = ScriptedTurn::slow(&parts, 25);
        }
    }
    let e = Env::new(script);
    let s = e.spawn(waits(500)).await;
    let check = start_check(&s, json!(["model"]), "\"check\":\"parts\"").await;
    let started = Instant::now();
    let rest = tokio::spawn(async move {
        let text = check.text().await.unwrap();
        (text, started.elapsed())
    });
    let (status, took) = quick_translate(&s).await;
    assert_eq!(status, 200, "no busy behind a check request");
    assert!(
        took > Duration::from_millis(500),
        "it waited for the tone request: {took:?}"
    );
    let (text, check_took) = rest.await.unwrap();
    assert!(text.contains("event: done"), "{text}");
    assert!(
        text.contains("She has waited for long."),
        "the check went on: {text}"
    );
    assert!(
        took + Duration::from_millis(800) < check_took,
        "the translation ran between tone and grammar: {took:?} vs {check_took:?}"
    );
}

/// 009 FR-020: the offline part of a phrase search does not wait for a running generation;
/// a busy model is part of the result, or the answer when only the model was asked.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn phrases_are_found_while_a_generation_runs() {
    let e = Env::with_phrases(slow_rule_script(), true);
    let s = e.spawn(waits(1_000)).await;
    let _running = start_stream(&s, SLOW).await;
    let t = Instant::now();
    let r = Running::client()
        .post(s.url("/v1/phrase"))
        .json(&json!({"query": "issue"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    assert!(
        t.elapsed() < Duration::from_millis(900),
        "{:?}",
        t.elapsed()
    );

    let ask = |parts: serde_json::Value| {
        Running::client()
            .post(s.url("/v1/phrase"))
            .json(
                &json!({"query": "issue", "sentence": "We discussed the issue.",
                          "parts": parts, "stream": parts.as_array().unwrap().len() == 1}),
            )
            .send()
    };
    let r = ask(json!(["offline", "model"])).await.unwrap();
    assert_eq!(r.status(), 200);
    let v: serde_json::Value = r.json().await.unwrap();
    assert_eq!(v["model"]["error"]["code"], "busy");
    assert_eq!(v["groups"][0]["kind"], "synonym");
    let r = ask(json!(["model"])).await.unwrap();
    assert_eq!(r.status(), 503);
    assert_eq!(r.headers()["retry-after"], "5");
}
