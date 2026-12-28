//! 003 T015: the v1 router with axum `oneshot`, the scripted engine and fixture
//! dictionaries (contracts/http-api.md; research R5, R6; FR-011a, FR-012).

mod common;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use common::*;
use offlinegloss_core::test_util::llm::WRITE_TEXT;
use offlinegloss_core::write::Category;
use offlinegloss_server::Auth;
use serde_json::json;

/// Every path that needs the token, with a valid request.
fn protected() -> Vec<Request<Body>> {
    vec![
        get("/v1/info"),
        get("/v1/dict/lookup?q=%D0%BA%D0%BD%D0%B8%D0%B3%D0%B0"),
        get("/v1/dict/suggest?q=abc"),
        post(
            "/v1/translate",
            &json!({"text": "Я читаю книгу.", "to": "zh"}),
        ),
        post("/v1/explain", &json!({"word": "книгами"})),
        post("/v1/write/check", &json!({"text": "We utilize it."})),
        post(
            "/v1/write/wordings",
            &json!({"text": "We utilize it.", "start": 3, "end": 10}),
        ),
        post("/v1/phrase", &json!({"query": "issue"})),
        get("/v1/phrase/functions"),
        get("/v1/nothing-here"),
    ]
}

fn without_auth(mut r: Request<Body>) -> Request<Body> {
    r.headers_mut().remove(header::AUTHORIZATION);
    r
}

fn with_header(mut r: Request<Body>, name: header::HeaderName, value: &str) -> Request<Body> {
    r.headers_mut().insert(name, value.parse().unwrap());
    r
}

#[tokio::test]
async fn health_needs_no_token() {
    let e = Env::new(script());
    let r = send(&e.router(), without_auth(get("/v1/health"))).await;
    assert_eq!(r.status, StatusCode::OK);
    let v = r.json();
    assert_eq!(v["status"], "ok");
    assert_eq!(v["api_version"], 1);
    assert_eq!(v["server_version"], env!("CARGO_PKG_VERSION"));
}

#[tokio::test]
async fn info_lists_engine_models_dictionaries_operations() {
    let e = Env::new(script());
    let r = send(&e.router(), get("/v1/info")).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    let v = r.json();
    assert_eq!(v["api_version"], 1);
    assert_eq!(v["engine"], json!({"kind": "local"}));
    assert_eq!(v["models"][0]["id"], "gen");
    assert_eq!(v["models"][0]["kind"], "general");
    let roles = v["models"][0]["roles"].as_array().unwrap();
    assert!(roles.contains(&json!("explain")) && roles.contains(&json!("translate")));
    assert_eq!(v["languages"], json!(["zh", "en", "ru"]));
    let dicts: Vec<_> = v["dictionaries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["id"].as_str().unwrap())
        .collect();
    assert_eq!(dicts, ["test-zh-en", "test-ru-en", "test-en"]);
    assert!(v["dictionaries"][0]["entries"].as_u64().unwrap() > 0);
    assert_eq!(
        v["operations"],
        json!([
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
        ])
    );
}

#[tokio::test]
async fn lookup_and_suggest_shapes() {
    let e = Env::new(script());
    let router = e.router();
    let r = send(
        &router,
        get("/v1/dict/lookup?q=%D0%BA%D0%BD%D0%B8%D0%B3%D0%B0%D0%BC%D0%B8"),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    let v = r.json();
    assert_eq!(v["query"], "книгами");
    assert_eq!(v["detected_lang"], "ru");
    assert_eq!(v["hits"][0]["dict_id"], "test-ru-en");
    assert_eq!(v["hits"][0]["entry"]["headword"], "книга");
    assert_eq!(v["suggestions"], json!([]));

    let r = send(&router, get("/v1/dict/lookup?q=%E4%B9%A6&lang=zh&limit=1")).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    assert_eq!(r.json()["hits"].as_array().unwrap().len(), 1);

    let r = send(&router, get("/v1/dict/suggest?q=%D0%BA%D0%BD%D0%B8")).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    let v = r.json();
    assert_eq!(v["prefix"], "кни");
    assert!(
        v["suggestions"]
            .as_array()
            .unwrap()
            .contains(&json!("книга"))
    );
}

#[tokio::test]
async fn translate_and_explain_shapes() {
    let e = Env::new(script());
    let router = e.router();
    let r = send(
        &router,
        post(
            "/v1/translate",
            &json!({"text": "Я читаю книгу.", "to": "zh"}),
        ),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    let v = r.json();
    assert_eq!(v["text"], "我在读书。");
    assert_eq!(v["from"], "ru");
    assert_eq!(v["to"], "zh");
    assert_eq!(v["detected"], true);
    assert_eq!(v["model"], "gen");
    assert!(v["model_reason"].is_string());
    assert_eq!(v["notes"], json!([]));
    assert_eq!(v["parts"], 1);
    assert!(v["ms"].is_u64());

    let r = send(
        &router,
        post(
            "/v1/explain",
            &json!({"word": "книгами", "context": "Он пришёл домой с книгами.", "lang": "en"}),
        ),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    let v = r.json();
    assert_eq!(v["word"], "книгами");
    assert_eq!(v["context"], "Он пришёл домой с книгами.");
    assert_eq!(v["lang"], "en");
    assert_eq!(v["from"], "ru");
    assert_eq!(v["model"], "gen");
    assert!(v["model_reason"].is_string());
    assert_eq!(v["notes"], json!([]));
    assert_eq!(v["backed_by_dictionary"], true);
    assert_eq!(v["dictionary"][0]["dict_id"], "test-ru-en");
    assert_eq!(v["explanation"]["lemma"], "книга");
    assert_eq!(v["explanation"]["senses"], json!(["book"]));
}

#[tokio::test]
async fn missing_or_wrong_token_is_401_everywhere_but_health() {
    let e = Env::new(script());
    let router = e.router();
    for req in protected() {
        let path = req.uri().to_string();
        let r = send(&router, without_auth(req)).await;
        assert_eq!(r.status, StatusCode::UNAUTHORIZED, "{path}");
        assert_eq!(r.code(), "unauthorized", "{path}");
        assert_eq!(r.headers[header::WWW_AUTHENTICATE], "Bearer");
    }
    for req in protected() {
        let path = req.uri().to_string();
        let r = send(
            &router,
            with_header(req, header::AUTHORIZATION, "Bearer wrong-token"),
        )
        .await;
        assert_eq!(r.status, StatusCode::UNAUTHORIZED, "{path}");
    }
    // A token of another scheme, and the right token with a different case, are refused.
    let r = send(
        &router,
        with_header(
            get("/v1/info"),
            header::AUTHORIZATION,
            &format!("Basic {TOKEN}"),
        ),
    )
    .await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    let r = send(
        &router,
        with_header(
            get("/v1/info"),
            header::AUTHORIZATION,
            &format!("Bearer {}", TOKEN.to_uppercase()),
        ),
    )
    .await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn wrong_token_wins_over_a_bad_body() {
    let e = Env::new(script());
    let router = e.router();
    let big = "x".repeat(300 * 1024);
    for req in [
        post_raw("/v1/translate", big.clone()),
        post_raw("/v1/translate", "{not json"),
        with_header(
            post_raw("/v1/translate", "{}"),
            header::CONTENT_TYPE,
            "text/plain",
        ),
    ] {
        let r = send(
            &router,
            with_header(req, header::AUTHORIZATION, "Bearer wrong"),
        )
        .await;
        assert_eq!(r.status, StatusCode::UNAUTHORIZED, "{}", r.text());
    }
}

#[tokio::test]
async fn invalid_input_is_400() {
    let e = Env::new(script());
    let router = e.router();
    let long = "я".repeat(10_001);
    let cases: Vec<(&str, Request<Body>)> = vec![
        ("no content type", {
            let mut r = post("/v1/translate", &json!({"text": "hi", "to": "zh"}));
            r.headers_mut().remove(header::CONTENT_TYPE);
            r
        }),
        (
            "text/plain",
            with_header(
                post("/v1/translate", &json!({"text": "hi", "to": "zh"})),
                header::CONTENT_TYPE,
                "text/plain",
            ),
        ),
        ("bad json", post_raw("/v1/translate", "{\"text\":")),
        ("missing text", post("/v1/translate", &json!({"to": "zh"}))),
        (
            "empty text",
            post("/v1/translate", &json!({"text": "  ", "to": "zh"})),
        ),
        (
            "long text",
            post("/v1/translate", &json!({"text": long, "to": "zh"})),
        ),
        (
            "bad lang",
            post("/v1/translate", &json!({"text": "hi", "to": "xx"})),
        ),
        ("empty word", post("/v1/explain", &json!({"word": ""}))),
        (
            "long word",
            post("/v1/explain", &json!({"word": "a".repeat(101)})),
        ),
        (
            "long context",
            post(
                "/v1/explain",
                &json!({"word": "книга", "context": "a".repeat(1001)}),
            ),
        ),
        ("empty q", get("/v1/dict/lookup?q=")),
        ("no q", get("/v1/dict/lookup")),
        (
            "long q",
            get(&format!("/v1/dict/lookup?q={}", "a".repeat(201))),
        ),
        ("limit 0", get("/v1/dict/lookup?q=book&limit=0")),
        ("limit 51", get("/v1/dict/suggest?q=book&limit=51")),
        ("limit text", get("/v1/dict/suggest?q=book&limit=many")),
        ("lookup lang", get("/v1/dict/lookup?q=book&lang=de")),
    ];
    for (name, req) in cases {
        let r = send(&router, req).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{name}: {}", r.text());
        assert_eq!(r.code(), "invalid_input", "{name}");
        assert!(!r.json()["error"]["message"].as_str().unwrap().is_empty());
    }
    // The character limit names the count.
    let r = send(
        &router,
        post(
            "/v1/translate",
            &json!({"text": "я".repeat(10_001), "to": "zh"}),
        ),
    )
    .await;
    assert!(r.text().contains("10001"), "{}", r.text());
}

#[tokio::test]
async fn origin_header_is_403_with_or_without_token() {
    let e = Env::new(script());
    let router = e.router();
    let mut reqs = protected();
    reqs.push(get("/v1/health"));
    for req in reqs {
        let path = req.uri().to_string();
        let with_token = with_header(req, header::ORIGIN, "http://example.com");
        let r = send(&router, with_token).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{path}");
        assert_eq!(r.code(), "forbidden");
    }
    let r = send(
        &router,
        with_header(without_auth(get("/v1/info")), header::ORIGIN, "null"),
    )
    .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn no_auth_accepts_only_local_host_names() {
    let e = Env::new(script());
    let router = e.router_with(Auth::None, quick());
    for host in [
        "127.0.0.1:7737",
        "localhost:7737",
        "[::1]:7737",
        "LOCALHOST",
        "127.0.0.1",
    ] {
        let r = send(
            &router,
            with_header(without_auth(get("/v1/info")), header::HOST, host),
        )
        .await;
        assert_eq!(r.status, StatusCode::OK, "{host}");
    }
    for host in [
        "evil.example.com",
        "evil.example.com:7737",
        "192.168.1.20:7737",
        "127.0.0.1.evil.com",
        "localhost.evil.com:7737",
    ] {
        let r = send(
            &router,
            with_header(without_auth(get("/v1/health")), header::HOST, host),
        )
        .await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{host}");
        assert_eq!(r.code(), "forbidden");
    }
    let mut r = without_auth(get("/v1/info"));
    r.headers_mut().remove(header::HOST);
    assert_eq!(send(&router, r).await.status, StatusCode::FORBIDDEN);
    // Origin is refused here too.
    let r = send(
        &router,
        with_header(
            without_auth(get("/v1/info")),
            header::ORIGIN,
            "http://localhost",
        ),
    )
    .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn no_cors_headers_anywhere() {
    let e = Env::new(script());
    let router = e.router();
    let preflight = Request::builder()
        .method(Method::OPTIONS)
        .uri("/v1/translate")
        .header(header::ORIGIN, "http://example.com")
        .header(header::ACCESS_CONTROL_REQUEST_METHOD, "POST")
        .body(Body::empty())
        .unwrap();
    let mut reqs = protected();
    reqs.push(get("/v1/health"));
    reqs.push(preflight);
    reqs.push(with_header(get("/v1/info"), header::ORIGIN, "http://x"));
    for req in reqs {
        let path = req.uri().to_string();
        let r = send(&router, req).await;
        assert!(
            !r.headers
                .keys()
                .any(|k| k.as_str().starts_with("access-control-")),
            "{path}: {:?}",
            r.headers
        );
    }
}

#[tokio::test]
async fn body_over_1_mib_is_413() {
    let e = Env::new(script());
    let text = "a".repeat(1030 * 1024);
    let r = send(
        &e.router(),
        post("/v1/translate", &json!({"text": text, "to": "zh"})),
    )
    .await;
    assert_eq!(r.status, StatusCode::PAYLOAD_TOO_LARGE, "{}", r.text());
    assert_eq!(r.code(), "payload_too_large");
}

#[tokio::test]
async fn ten_thousand_escaped_cyrillic_characters_are_accepted() {
    let e = Env::new(script());
    // Python's json.dumps default: every non-ASCII character as \uXXXX (6 bytes).
    let escaped: String = "я"
        .repeat(10_000)
        .chars()
        .map(|c| format!("\\u{:04x}", c as u32))
        .collect();
    let body = format!(r#"{{"text":"{escaped}","to":"zh","from":"ru"}}"#);
    assert!(body.len() > 60_000 && body.len() < 256 * 1024);
    let r = send(&e.router(), post_raw("/v1/translate", body)).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
}

#[tokio::test]
async fn unknown_path_is_404_and_wrong_method_405() {
    let e = Env::new(script());
    let router = e.router();
    let r = send(&router, get("/v2/info")).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    assert_eq!(r.code(), "not_found");
    let r = send(&router, get("/v1/translate")).await;
    assert_eq!(r.status, StatusCode::METHOD_NOT_ALLOWED);
    assert_eq!(r.code(), "invalid_input");
}

#[tokio::test]
async fn unknown_model_is_not_found() {
    let e = Env::new(script());
    let r = send(
        &e.router(),
        post(
            "/v1/translate",
            &json!({"text": "Я читаю книгу.", "to": "zh", "model": "no-such-model"}),
        ),
    )
    .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND, "{}", r.text());
    assert_eq!(r.code(), "not_found");
    assert!(r.text().contains("no-such-model"));
}

#[tokio::test]
async fn no_model_is_model_needed_while_lookup_works() {
    let e = Env::without_model(script());
    let router = e.router();
    for req in [
        post(
            "/v1/translate",
            &json!({"text": "Я читаю книгу.", "to": "zh"}),
        ),
        post("/v1/explain", &json!({"word": "книгами"})),
    ] {
        let r = send(&router, req).await;
        assert_eq!(r.status, StatusCode::SERVICE_UNAVAILABLE, "{}", r.text());
        assert_eq!(r.code(), "model_needed");
    }
    let r = send(&router, get("/v1/dict/lookup?q=book")).await;
    assert_eq!(r.status, StatusCode::OK);
    let r = send(&router, get("/v1/info")).await;
    assert_eq!(r.json()["models"], json!([]));
}

#[tokio::test]
async fn one_log_line_per_request_without_text() {
    let e = Env::new(script());
    let router = e.router();
    send(&router, get("/v1/dict/lookup?q=book")).await;
    send(
        &router,
        post(
            "/v1/translate",
            &json!({"text": "Я читаю книгу.", "to": "zh"}),
        ),
    )
    .await;
    send(&router, without_auth(get("/v1/info"))).await;
    let lines = e.log_lines();
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert!(lines[0].contains(" lookup 200 "), "{}", lines[0]);
    assert!(
        lines[1].contains(" translate 200 ") && lines[1].ends_with(" gen"),
        "{}",
        lines[1]
    );
    assert!(lines[2].contains(" info 401 "), "{}", lines[2]);
    // 2026-12-15T10:02:11Z lookup 200 3ms
    let time = lines[0].split(' ').next().unwrap();
    assert!(time.len() == 20 && time.ends_with('Z'), "{time}");
    for l in &lines {
        assert!(!l.contains("book") && !l.contains("книг"), "{l}");
    }
}

// ------------------------------------------------------------------ 008: writing check

fn quotes_fit(text: &str, findings: &serde_json::Value) {
    let chars: Vec<char> = text.chars().collect();
    for p in findings
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|f| f["places"].as_array().unwrap())
    {
        let at = |k: &str| p[k].as_u64().unwrap() as usize;
        let quote: String = chars[at("start")..at("end")].iter().collect();
        assert_eq!(p["quote"], quote);
    }
}

#[tokio::test]
async fn write_check_with_rules_needs_no_model() {
    let e = Env::without_model(script());
    // Positions are characters, not bytes.
    let text = "“Café” is open. We utilize it.";
    let r = send(&e.router(), post("/v1/write/check", &json!({"text": text}))).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    let v = r.json();
    assert_eq!(v["profile"], "document");
    assert_eq!(v["audience"], "general");
    for k in ["intent", "main_message", "tone", "model"] {
        assert!(v[k].is_null(), "{k}: {v}");
    }
    assert_eq!(v["summary"]["sentences"], 2);
    assert_eq!(v["summary"]["by_category"]["simpler_word"], 1);
    quotes_fit(text, &v["findings"]);
    let f = v["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["category"] == "simpler_word")
        .unwrap();
    assert_eq!(
        (&f["origin"], &f["places"][0]["start"]),
        (&json!("rule"), &json!(19))
    );
    // No whole rewritten text in any answer (FR-025).
    assert!(v.get("text").is_none());
    assert!(e.log_lines()[0].contains(" write_check 200 "));
}

#[tokio::test]
async fn write_check_uses_the_servers_settings() {
    let e = Env::without_model(script());
    e.set(|s| s.write.off = vec![Category::SimplerWord]);
    let r = send(
        &e.router(),
        post("/v1/write/check", &json!({"text": "We utilize it."})),
    )
    .await;
    let v = r.json();
    assert_eq!(v["summary"]["off"], json!(["simpler_word"]));
    assert_eq!(v["summary"]["by_category"].get("simpler_word"), None);
}

#[tokio::test]
async fn write_check_with_the_model() {
    let e = Env::new(write_script());
    let router = e.router();
    let both = json!({"text": WRITE_TEXT, "parts": ["rules", "model"]});
    let r = send(&router, post("/v1/write/check", &both)).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    let v = r.json();
    assert_eq!(v["intent"], "request");
    assert_eq!(v["intent_proposed"], true);
    assert_eq!(v["tone"]["fits"], true);
    assert_eq!(v["main_message"]["quote"], "Could you please check it?");
    assert_eq!(
        (&v["model"]["id"], &v["model"]["error"]),
        (&json!("gen"), &json!(null))
    );
    quotes_fit(WRITE_TEXT, &v["findings"]);
    let count = |v: &serde_json::Value, origin: &str| {
        let f = v["findings"].as_array().unwrap();
        f.iter().filter(|f| f["origin"] == origin).count()
    };
    assert!(count(&v, "rule") > 0 && count(&v, "model") > 0);
    assert!(e.log_lines()[0].ends_with(" gen"));

    let model = json!({"text": WRITE_TEXT, "parts": ["model"]});
    let m = send(&router, post("/v1/write/check", &model)).await.json();
    assert_eq!(
        (count(&m, "rule"), count(&m, "model")),
        (0, count(&v, "model"))
    );
    assert_eq!(m["summary"]["words"], v["summary"]["words"]);
    assert_eq!(m["summary"]["by_category"].get("simpler_word"), None);
}

#[tokio::test]
async fn a_failed_model_part_keeps_the_rule_findings() {
    let e = Env::without_model(script());
    let router = e.router();
    let r = send(
        &router,
        post(
            "/v1/write/check",
            &json!({"text": WRITE_TEXT, "parts": ["rules", "model"]}),
        ),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    let v = r.json();
    assert_eq!(v["model"]["error"]["code"], "model_needed");
    assert!(!v["findings"].as_array().unwrap().is_empty());
    let r = send(
        &router,
        post(
            "/v1/write/check",
            &json!({"text": WRITE_TEXT, "parts": ["model"]}),
        ),
    )
    .await;
    assert_eq!(r.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(r.code(), "model_needed");
}

#[tokio::test]
async fn write_input_is_checked() {
    let e = Env::new(write_script());
    let router = e.router();
    let long = "We left. ".repeat(3_400);
    let check = "/v1/write/check";
    let wordings = "/v1/write/wordings";
    for (path, body) in [
        (check, json!({"text": "  "})),
        // Without a model its paragraphs are checked (011 FR-020).
        (
            check,
            json!({"text": "Я читаю книгу.", "parts": ["rules", "model"]}),
        ),
        (check, json!({"text": "We left. ".repeat(12_000)})),
        (check, json!({"text": long, "parts": ["model"]})),
        (check, json!({"text": long, "parts": ["rules", "model"]})),
        (check, json!({"text": "We left.", "parts": []})),
        (check, json!({"text": "We left.", "parts": ["all"]})),
        (check, json!({"text": "We left.", "intent": "memo"})),
        (check, json!({})),
        (wordings, json!({"text": "We left.", "start": 3, "end": 3})),
        (wordings, json!({"text": "We left.", "start": 3, "end": 9})),
        (wordings, json!({"text": "We left."})),
        (wordings, json!({"text": long, "start": 0, "end": 2})),
        (
            wordings,
            json!({"text": "We left.", "start": 0, "end": 2, "problem": "x".repeat(301)}),
        ),
        (
            wordings,
            json!({"text": "We left.\n\nThey came.", "start": 0, "end": 14}),
        ),
    ] {
        let r = send(&router, post(path, &body)).await;
        let what: String = body.to_string().chars().take(90).collect();
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{what}: {}", r.text());
        assert_eq!(r.code(), "invalid_input", "{what}");
    }
    // The rules alone take a long text.
    let r = send(&router, post(check, &json!({"text": long}))).await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(e.loader.loads().is_empty(), "no model for wrong input");
}

#[tokio::test]
async fn write_wordings_shape() {
    let e = Env::new(write_script());
    let start = WRITE_TEXT.find("utilize").unwrap();
    let mut body = json!({"text": WRITE_TEXT, "start": start, "end": start + 7});
    let router = e.router();
    let v = send(&router, post("/v1/write/wordings", &body))
        .await
        .json();
    assert_eq!(v["suggestions"], json!(["We use the new contract."]));
    let quote = "We utilize the new contract.";
    let at = WRITE_TEXT.find(quote).unwrap();
    assert_eq!(
        v["place"],
        json!({"start": at, "end": at + quote.len(), "quote": quote})
    );
    assert_eq!(
        (&v["model"], &v["model_reason"]),
        (&json!("gen"), &json!("active"))
    );
    body["needs_fact"] = true.into();
    let v = send(&router, post("/v1/write/wordings", &body))
        .await
        .json();
    assert_eq!(v["suggestions"], json!([]), "no placeholder, so no help");
}

/// 010 US3: `/v1/write/sections` is instant and needs no model; a wrong choice of sections is
/// `invalid_input` with the list; `info` names the operation and the features.
#[tokio::test]
async fn write_sections_and_choices() {
    let e = Env::without_model(script());
    let router = e.router();
    let text = "Intro words here.\n\n# Costs\n\nWe utilize the tool.\n\n# Plans\n\nIn order to grow we hire.\n";
    let r = send(&router, post("/v1/write/sections", &json!({"text": text}))).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    let v = r.json();
    assert_eq!(v["chars"], text.chars().count());
    let headings: Vec<&str> = v["sections"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["heading"].as_str().unwrap())
        .collect();
    assert_eq!(headings, ["", "Costs", "Plans"]);
    assert_eq!(v["sections"][1]["start"], text.find("# Costs").unwrap());

    let r = send(
        &router,
        post("/v1/write/check", &json!({"text": text, "sections": [7]})),
    )
    .await;
    assert_eq!(r.code(), "invalid_input");
    assert!(r.text().contains("Plans"), "{}", r.text());
    let r = send(&router, post("/v1/write/check", &json!({"text": text, "sections": ["Plans"], "only": ["redundant", "filler", "simpler_word", "grammar"]}))).await;
    let v = r.json();
    assert!(
        v["findings"]
            .as_array()
            .unwrap()
            .iter()
            .all(|f| f["places"][0]["start"].as_u64().unwrap() as usize
                >= text.find("# Plans").unwrap()),
        "{v}"
    );
    assert_eq!(
        v["summary"]["not_run"],
        json!([{"check": "grammar", "reason": "needs_ai"}])
    );
    let r = send(&router, post("/v1/write/sections", &json!({"text": "  "}))).await;
    assert_eq!(r.code(), "invalid_input");

    let info = send(&router, get("/v1/info")).await.json();
    assert!(
        info["operations"]
            .as_array()
            .unwrap()
            .contains(&json!("write_sections")),
        "{info}"
    );
    assert_eq!(
        info["features"],
        json!([
            "write_long",
            "write_only",
            "write_sections",
            "write_paragraphs",
            "write_languages",
            "text"
        ])
    );
    for o in ["text_structure", "text_repair", "text_breaks"] {
        assert!(
            info["operations"].as_array().unwrap().contains(&json!(o)),
            "{info}"
        );
    }
}

// ------------------------------------------------------------------ 011: any text

/// Raw text: a split word, a page number and lines that break inside sentences.
const RAW: &str = "Мастер пришёл рано утром и сразу начал рабо-\nту в подвале старого дома, где было холодно\n\
                   и темно, но света хватало для всех.\n\n42\n\nПотом он закрыл дверь и ушёл домой.\n";

#[tokio::test]
async fn text_structure_gives_paragraphs_in_every_format() {
    let e = Env::without_model(script());
    let router = e.router();
    let ask = |body: serde_json::Value| {
        let router = router.clone();
        async move { send(&router, post("/v1/text/structure", &body)).await }
    };
    let text = "* Costs\n\nWe paid more. It hurt.\n\n- one\n- two\n";
    let v = ask(json!({"text": text, "format": "org"})).await.json();
    assert_eq!(v["chars"], text.chars().count());
    assert_eq!((&v["lang"], &v["looks_raw"]), (&json!("en"), &json!(false)));
    assert_eq!(
        v["headings"],
        json!([{"text": "Costs", "start": 2, "end": 7}])
    );
    let p = &v["paragraphs"][0];
    assert_eq!(
        (&p["number"], &p["kind"], &p["start"], &p["sentences"]),
        (&json!(1), &json!("paragraph"), &json!(9), &json!(2))
    );
    assert_eq!(
        (&p["heading"], &p["assumed"]),
        (&json!("Costs"), &json!(false))
    );
    assert_eq!(v["paragraphs"][1]["kind"], "list");
    // The same text as Markdown has a list item there.
    let v = ask(json!({"text": text})).await.json();
    assert_eq!(v["headings"], json!([]));

    for (body, why) in [
        (
            json!({"text": text, "format": "word"}),
            "unknown format 'word' (known: plain, markdown, org)",
        ),
        (json!({"text": " "}), "empty"),
        (
            json!({"text": "El informe no está listo y los datos son de ayer."}),
            "supported are English, Russian and Chinese",
        ),
        (
            json!({"text": "We left. ".repeat(12_000)}),
            "at most 100000",
        ),
        (json!({}), "text"),
    ] {
        let r = ask(body).await;
        assert_eq!(
            (r.status, r.code().as_str()),
            (StatusCode::BAD_REQUEST, "invalid_input")
        );
        assert!(r.text().contains(why), "{}", r.text());
    }
}

/// The longest text fits, also in Chinese and when a client escapes every letter.
#[tokio::test]
async fn text_of_100_000_characters_in_every_language() {
    let e = Env::without_model(script());
    let router = e.router();
    for sentence in ["We left. ", "Мы ушли. ", "我们走了。"] {
        let mut text = sentence.repeat(100_000 / sentence.chars().count());
        text.truncate(text.trim_end().len());
        let r = send(&router, post("/v1/text/structure", &json!({"text": text}))).await;
        assert_eq!(r.status, StatusCode::OK, "{sentence}");
        let escaped: String = text
            .chars()
            .map(|c| format!("\\u{:04x}", c as u32))
            .collect();
        let body = format!(r#"{{"text":"{escaped}"}}"#);
        let r = send(&router, post_raw("/v1/text/structure", body)).await;
        assert_eq!(r.status, StatusCode::OK, "{sentence} escaped");
    }
}

#[tokio::test]
async fn text_repair_with_refused_changes() {
    let e = Env::without_model(script());
    let router = e.router();
    let ask = |refuse: serde_json::Value| {
        let router = router.clone();
        async move {
            let body = json!({"text": RAW, "format": "plain", "refuse": refuse});
            send(&router, post("/v1/text/repair", &body)).await
        }
    };
    let v = ask(json!([])).await.json();
    let text = v["text"].as_str().unwrap();
    assert!(
        text.contains("начал работу в подвале старого дома, где было холодно и темно"),
        "{text}"
    );
    assert!(!text.contains("42"), "{text}");
    assert_eq!(
        (&v["lang"], &v["nothing_to_do"]),
        (&json!("ru"), &json!(false))
    );
    let c = &v["changes"][0];
    assert_eq!(
        (&c["id"], &c["kind"], &c["line"]),
        (&json!("c1"), &json!("join_word"), &json!(1))
    );
    assert!(c["certain"].is_boolean() && !c["reason"].as_str().unwrap().is_empty());
    assert_eq!(
        (&v["counts"]["join_word"], &v["counts"]["page_number"]),
        (&json!(1), &json!(1))
    );

    // By id and by kind.
    let v = ask(json!(["c1", "page_number"])).await.json();
    let text = v["text"].as_str().unwrap();
    assert!(text.contains("рабо-") && text.contains("42"), "{text}");
    assert_eq!(v["counts"]["page_number"], serde_json::Value::Null);
    let r = ask(json!(["c99"])).await;
    assert_eq!(r.code(), "invalid_input");
    assert!(r.text().contains("c99"), "{}", r.text());

    let clean = json!({"text": "We left early.\n"});
    let v = send(&router, post("/v1/text/repair", &clean)).await.json();
    assert_eq!(
        (&v["nothing_to_do"], &v["text"]),
        (&json!(true), &clean["text"])
    );
}

/// Two emails' worth of paragraphs that are too long, in an email.
fn long_mail() -> String {
    let long = "The warehouse opened in July. All goods lie in the warehouse. The warehouse has labels. \
                Drivers choose a shift. The first shift starts at six. Drivers like the early shift.";
    format!("Subject: News\n\nPlease read this.\n\n{long}\n\n{long}\n")
}

#[tokio::test]
async fn text_breaks_in_chosen_paragraphs_with_the_servers_limits() {
    let e = Env::without_model(script());
    let ask = |router: axum::Router, body: serde_json::Value| async move {
        send(&router, post("/v1/text/breaks", &body)).await
    };
    let text = long_mail();
    let v = ask(e.router(), json!({"text": text})).await.json();
    let all = v["breaks"].as_array().unwrap().clone();
    assert_eq!((all.len(), &v["lang"]), (2, &json!("en")), "{v}");
    let at = all[0]["at"].as_u64().unwrap() as usize;
    assert!(text[at..].starts_with("Drivers choose a shift."), "{v}");
    assert_eq!(
        (&all[0]["id"], &all[0]["paragraph"]),
        (&json!("b1"), &json!(2))
    );
    assert!(all[0]["reason"].as_str().unwrap().contains("warehouse"));
    for (chosen, want) in [
        (json!([3]), &all[1..]),
        (json!(["2-3"]), &all[..]),
        (json!([1]), &all[..0]),
    ] {
        let v = ask(e.router(), json!({"text": text, "paragraphs": chosen}))
            .await
            .json();
        assert_eq!(v["breaks"].as_array().unwrap(), want, "{chosen}");
    }
    let r = ask(e.router(), json!({"text": text, "paragraphs": [12]})).await;
    assert_eq!(r.code(), "invalid_input");
    assert!(
        r.text()
            .contains("there is no paragraph 12; the text has 3"),
        "{}",
        r.text()
    );

    // Not an email: five sentences are no limit. The server's settings count.
    let doc = text.split_once("\n\n").unwrap().1;
    let v = ask(e.router(), json!({"text": doc})).await.json();
    assert_eq!(v["breaks"], json!([]));
    e.set(|s| s.write.document.paragraph_sentences = Some(4));
    let v = ask(e.router(), json!({"text": doc})).await.json();
    assert_eq!(v["breaks"].as_array().unwrap().len(), 2);
}

/// Nothing here waits for the model.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn text_paths_answer_while_the_model_works() {
    let e = Env::new(slow_script(200, 25));
    let s = e.spawn(quick()).await;
    let url = s.url("/v1/translate");
    let job = tokio::spawn(async move {
        let body = json!({"text": "Я читаю книгу.", "to": "zh"});
        Running::client()
            .post(url)
            .json(&body)
            .send()
            .await
            .unwrap()
            .status()
    });
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    for path in ["structure", "repair", "breaks"] {
        let r = Running::client()
            .post(s.url(&format!("/v1/text/{path}")))
            .json(&json!({"text": RAW}))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200, "{path}");
    }
    assert!(!job.is_finished(), "the model is still busy");
    job.abort();
}

/// 011 FR-004, FR-018, FR-020 in a check: chosen paragraphs, Org, Russian, breaks.
#[tokio::test]
async fn write_check_takes_paragraphs_formats_and_languages() {
    let e = Env::without_model(script());
    let router = e.router();
    let ask = |body: serde_json::Value| {
        let router = router.clone();
        async move { send(&router, post("/v1/write/check", &body)).await }
    };
    let text = "We utilize one.\n\nWe utilize two.\n\nWe utilize three.\n\nWe utilize four.\n";
    let v = ask(json!({"text": text, "paragraphs": [1, "3-4"]}))
        .await
        .json();
    let mut numbers: Vec<u64> = v["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["paragraph"].as_u64().unwrap())
        .collect();
    numbers.dedup();
    assert_eq!(numbers, [1, 3, 4]);
    for (body, why) in [
        (
            json!({"text": text, "paragraphs": [1], "sections": [1]}),
            "not both",
        ),
        (
            json!({"text": text, "paragraphs": [12]}),
            "there is no paragraph 12; the text has 4",
        ),
        (
            json!({"text": text, "paragraphs": ["x"]}),
            "not a paragraph number",
        ),
        (
            json!({"text": text, "format": "word"}),
            "unknown format 'word'",
        ),
    ] {
        let r = ask(body).await;
        assert_eq!(r.code(), "invalid_input");
        assert!(r.text().contains(why), "{}", r.text());
    }

    let org = "* Costs\n\nWe utilize it.\n\nIt works.\n";
    let v = ask(json!({"text": org, "format": "org"})).await.json();
    assert_eq!(v["findings"][0]["heading"], "Costs");
    let sections = post("/v1/write/sections", &json!({"text": org, "format": "org"}));
    assert_eq!(
        send(&router, sections).await.json()["sections"][0]["heading"],
        "Costs"
    );

    let long = "Склад открылся в июле. Все товары лежат на складе. На складе есть надписи. Водители \
                выбирают смену. Первая смена начинается в шесть. Водители любят раннюю смену.";
    let body = json!({"text": format!("Прочитайте это.\n\n{long}"), "profile": "email", "only": ["long_paragraph"]});
    let v = ask(body.clone()).await.json();
    assert_eq!(v["summary"]["lang"], "ru");
    let f = &v["findings"][0];
    assert_eq!(
        (&f["rule"], &f["category"], &f["paragraph"]),
        (&json!("long_paragraph"), &json!("long_sentence"), &json!(2))
    );
    assert!(
        f["breaks"][0]["quote"]
            .as_str()
            .unwrap()
            .starts_with("Водители"),
        "{v}"
    );
    let v = ask(json!({"text": long})).await.json();
    let not_run = v["summary"]["not_run"].as_array().unwrap();
    assert!(
        not_run.contains(&json!({"check": "spelling", "reason": "language"})),
        "{v}"
    );
    let mut with_model = body;
    with_model["parts"] = json!(["rules", "model"]);
    let r = ask(with_model).await;
    assert_eq!(r.code(), "invalid_input");
    assert!(
        r.text().contains("the AI check reads English texts"),
        "{}",
        r.text()
    );
}

// ------------------------------------------------------------------ 009: phrase finder

/// The kinds of the groups, each once, in order.
fn kinds(v: &serde_json::Value) -> Vec<&str> {
    let mut k: Vec<&str> = v["groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["kind"].as_str().unwrap())
        .collect();
    k.dedup();
    k
}

#[tokio::test]
async fn phrase_offline_needs_no_model() {
    let e = Env::with_phrases(script(), false);
    let r = send(&e.router(), post("/v1/phrase", &json!({"query": "issue"}))).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    let v = r.json();
    assert_eq!(v["query"], "issue");
    assert!(v["model"].is_null());
    assert!(kinds(&v).iter().all(|k| *k == "synonym"), "{v}");
    assert_eq!(v["groups"][0]["results"][0]["source"], "thesaurus");
    assert!(
        e.log_lines()[0].contains(" phrase 200 "),
        "{:?}",
        e.log_lines()
    );

    // An inflected form leads to its base form; a bank function needs no thesaurus.
    let v = send(
        &e.router(),
        post("/v1/phrase", &json!({"query": "improved"})),
    )
    .await
    .json();
    assert_eq!(v["base_form"], "improve");
    let e = Env::without_model(script());
    let v = send(
        &e.router(),
        post("/v1/phrase", &json!({"query": "request"})),
    )
    .await
    .json();
    assert_eq!(kinds(&v), ["bank"]);
    assert_eq!(v["skipped"][0]["check"], "synonyms");
}

#[tokio::test]
async fn phrase_with_the_model() {
    let e = Env::with_phrases(phrase_script(), true);
    let router = e.router();
    let both =
        json!({"query": "issue", "sentence": PHRASE_SENTENCE, "parts": ["offline", "model"]});
    let r = send(&router, post("/v1/phrase", &both)).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    let v = r.json();
    assert_eq!(kinds(&v), ["synonym", "phrasing"]);
    let phrasing = v["groups"].as_array().unwrap().last().unwrap();
    // The second replacement changed more than the word.
    assert_eq!(phrasing["results"].as_array().unwrap().len(), 1, "{v}");
    assert_eq!(
        phrasing["results"][0]["sentence"],
        "We discussed the matter."
    );
    assert_eq!(
        (&v["model"]["id"], &v["model"]["error"]),
        (&json!("gen"), &json!(null))
    );
    assert!(e.log_lines()[0].ends_with(" gen"), "{:?}", e.log_lines());

    let model = json!({"query": "issue", "sentence": PHRASE_SENTENCE, "parts": ["model"]});
    let m = send(&router, post("/v1/phrase", &model)).await.json();
    assert_eq!(kinds(&m), ["phrasing"]);
}

#[tokio::test]
async fn a_failed_model_part_keeps_the_offline_results() {
    let e = Env::with_phrases(phrase_script(), false);
    let router = e.router();
    let ask = |parts: serde_json::Value| {
        post(
            "/v1/phrase",
            &json!({"query": "issue", "sentence": PHRASE_SENTENCE, "parts": parts}),
        )
    };
    let r = send(&router, ask(json!(["offline", "model"]))).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    let v = r.json();
    assert_eq!(v["model"]["error"]["code"], "model_needed");
    assert_eq!(kinds(&v), ["synonym"]);
    let r = send(&router, ask(json!(["model"]))).await;
    assert_eq!(r.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(r.code(), "model_needed");
}

#[tokio::test]
async fn phrase_input_is_checked() {
    let e = Env::with_phrases(phrase_script(), true);
    let router = e.router();
    let long = "word ".repeat(50);
    for body in [
        json!({"query": ""}),
        json!({"query": long}),
        json!({"query": "книга"}),
        json!({"query": "issue", "parts": []}),
        json!({"query": "issue", "register": "unknown"}),
        json!({"query": "topic", "sentence": PHRASE_SENTENCE}),
        json!({"query": "issue", "sentence": PHRASE_SENTENCE, "kinds": ["idiom"],
               "parts": ["model"]}),
        json!({"query": "issue", "kinds": ["synonym"], "parts": ["model"]}),
        json!({"query": "issue", "kinds": ["simile"]}),
        json!({"text": "issue"}),
    ] {
        let r = send(&router, post("/v1/phrase", &body)).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{body}: {}", r.text());
        assert_eq!(r.code(), "invalid_input", "{body}");
    }
    // Nothing was asked of the model.
    assert!(e.loader.loads().is_empty());
}

#[tokio::test]
async fn phrase_functions_list_the_bank() {
    let e = Env::without_model(script());
    let r = send(&e.router(), get("/v1/phrase/functions")).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    let v = r.json();
    let f = v["functions"].as_array().unwrap();
    assert!(f.iter().any(|f| f["id"] == "request"), "{v}");
    assert!(f.iter().all(|f| f["phrases"].as_u64().unwrap() > 0));
    assert!(e.log_lines()[0].contains(" phrase 200 "));
}
