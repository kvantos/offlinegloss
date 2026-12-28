//! 003 T042: the MCP tools over streamable HTTP at `/mcp` on a real socket: the token, the
//! browser protection, and the same tools and results as the HTTP API (FR-011a, FR-022;
//! contracts/mcp-tools.md).

mod common;

use common::{Env, Running, TOKEN, quick, script};
use serde_json::{Value, json};

/// An MCP session over HTTP (protocol 2025-11-25, `Mcp-Session-Id`).
struct Session {
    http: reqwest::Client,
    url: String,
    id: Option<String>,
    next: i64,
}

impl Session {
    async fn open(running: &Running) -> Self {
        let mut s = Self {
            http: Running::client(),
            url: running.url("/mcp"),
            id: None,
            next: 1,
        };
        let (status, headers, init) = s
            .send(json!({
                "jsonrpc": "2.0", "id": 0, "method": "initialize",
                "params": {
                    "protocolVersion": "2025-11-25",
                    "capabilities": {},
                    "clientInfo": {"name": "test-host", "version": "1"}
                }
            }))
            .await;
        assert_eq!(status, 200, "{init:?}");
        assert_eq!(init[0]["result"]["serverInfo"]["name"], "offlinegloss");
        s.id = headers
            .get("mcp-session-id")
            .map(|v| v.to_str().unwrap().to_owned());
        assert!(s.id.is_some(), "a session id");
        let (status, _, _) = s
            .send(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))
            .await;
        assert!(status == 202 || status == 200, "{status}");
        s
    }

    /// Posts one message; returns status, headers and the JSON-RPC messages of the answer
    /// (plain JSON or an event stream).
    async fn send(&self, msg: Value) -> (u16, reqwest::header::HeaderMap, Vec<Value>) {
        let mut req = self
            .http
            .post(&self.url)
            .header("Accept", "application/json, text/event-stream")
            .header("Content-Type", "application/json")
            .header("MCP-Protocol-Version", "2025-11-25")
            .body(msg.to_string());
        if let Some(id) = &self.id {
            req = req.header("Mcp-Session-Id", id);
        }
        let res = req.send().await.unwrap();
        let status = res.status().as_u16();
        let headers = res.headers().clone();
        let body = res.text().await.unwrap();
        (status, headers, messages(&body))
    }

    async fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next;
        self.next += 1;
        let (status, _, msgs) = self
            .send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))
            .await;
        assert_eq!(status, 200, "{msgs:?}");
        msgs.into_iter()
            .find(|m| m["id"] == id)
            .unwrap_or_else(|| panic!("no answer to {method}"))
    }

    async fn call(&mut self, tool: &str, args: Value) -> Value {
        self.request("tools/call", json!({"name": tool, "arguments": args}))
            .await["result"]
            .clone()
    }
}

/// JSON-RPC messages in a JSON body or in the `data:` lines of an event stream.
fn messages(body: &str) -> Vec<Value> {
    if let Ok(v) = serde_json::from_str::<Value>(body) {
        return vec![v];
    }
    body.lines()
        .filter_map(|l| l.strip_prefix("data:"))
        .filter_map(|d| serde_json::from_str(d.trim()).ok())
        .collect()
}

fn init_body() -> String {
    json!({
        "jsonrpc": "2.0", "id": 0, "method": "initialize",
        "params": {"protocolVersion": "2025-11-25", "capabilities": {},
                   "clientInfo": {"name": "t", "version": "1"}}
    })
    .to_string()
}

#[tokio::test(flavor = "multi_thread")]
async fn mcp_needs_the_token() {
    let env = Env::new(script());
    let running = env.spawn(quick()).await;
    let res = reqwest::Client::new()
        .post(running.url("/mcp"))
        .header("Accept", "application/json, text/event-stream")
        .header("Content-Type", "application/json")
        .body(init_body())
        .send()
        .await
        .unwrap();
    assert_eq!(res.status().as_u16(), 401);
    assert_eq!(res.headers()["www-authenticate"], "Bearer");
    let body: Value = res.json().await.unwrap();
    assert_eq!(body["error"]["code"], "unauthorized");

    let res = reqwest::Client::new()
        .post(running.url("/mcp"))
        .bearer_auth("wrong")
        .header("Accept", "application/json, text/event-stream")
        .header("Content-Type", "application/json")
        .body(init_body())
        .send()
        .await
        .unwrap();
    assert_eq!(res.status().as_u16(), 401);
    assert!(
        env.log_lines().iter().any(|l| l.contains(" mcp 401 ")),
        "{:?}",
        env.log_lines()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn web_pages_get_403() {
    let env = Env::new(script());
    let running = env.spawn(quick()).await;
    let res = Running::client()
        .post(running.url("/mcp"))
        .header("Origin", "http://example.com")
        .header("Accept", "application/json, text/event-stream")
        .header("Content-Type", "application/json")
        .body(init_body())
        .send()
        .await
        .unwrap();
    assert_eq!(res.status().as_u16(), 403);
    let body: Value = res.json().await.unwrap();
    assert_eq!(body["error"]["code"], "forbidden");
}

#[tokio::test(flavor = "multi_thread")]
async fn same_tools_and_results_as_the_api() {
    let env = Env::new(script());
    let running = env.spawn(quick()).await;
    let api = Running::client();
    let mut s = Session::open(&running).await;

    let list = s.request("tools/list", json!({})).await;
    let mut names: Vec<&str> = list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    names.sort_unstable();
    assert_eq!(
        names,
        [
            "check_text",
            "explain",
            "find_phrases",
            "info",
            "list_sections",
            "lookup",
            "repair_text",
            "suggest",
            "suggest_breaks",
            "suggest_wordings",
            "text_structure",
            "translate"
        ]
    );

    let r = s.call("lookup", json!({"q": "книгами"})).await;
    let expected: Value = api
        .get(running.url("/v1/dict/lookup?q=%D0%BA%D0%BD%D0%B8%D0%B3%D0%B0%D0%BC%D0%B8"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(r["structuredContent"], expected);

    let args = json!({"text": "Я читаю книгу.", "to": "zh"});
    let r = s.call("translate", args.clone()).await;
    assert_ne!(r["isError"], true, "{r}");
    let mut expected: Value = api
        .post(running.url("/v1/translate"))
        .json(&args)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let mut got = r["structuredContent"].clone();
    got.as_object_mut().unwrap().remove("ms");
    expected.as_object_mut().unwrap().remove("ms");
    assert_eq!(got, expected);

    let args = json!({"word": "книгами", "lang": "en"});
    let r = s.call("explain", args.clone()).await;
    let expected: Value = api
        .post(running.url("/v1/explain"))
        .json(&args)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(r["structuredContent"], expected);

    let r = s.call("find_phrases", json!({"query": "request"})).await;
    assert_ne!(r["isError"], true, "{r}");
    let expected: Value = api
        .post(running.url("/v1/phrase"))
        .json(&json!({"query": "request"}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(r["structuredContent"], expected);

    let r = s.call("info", json!({})).await;
    let expected: Value = api
        .get(running.url("/v1/info"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(r["structuredContent"], expected);

    // Error results as over stdio.
    let r = s.call("translate", json!({"text": "hi", "to": "de"})).await;
    assert_eq!(r["isError"], true);
    assert_eq!(r["structuredContent"]["error"]["code"], "invalid_input");

    assert!(
        env.log_lines().iter().any(|l| l.contains(" mcp 200 ")),
        "{:?}",
        env.log_lines()
    );
    // The token never shows up in the log.
    assert!(!env.log_lines().iter().any(|l| l.contains(TOKEN)));
}

#[tokio::test(flavor = "multi_thread")]
async fn open_sessions_do_not_hold_up_shutdown() {
    let env = Env::new(script());
    let mut running = env.spawn(quick()).await;
    let s = Session::open(&running).await;
    // The standalone event stream a host keeps open for server messages.
    let stream = s
        .http
        .get(&s.url)
        .header("Accept", "text/event-stream")
        .header("MCP-Protocol-Version", "2025-11-25")
        .header("Mcp-Session-Id", s.id.clone().unwrap())
        .send()
        .await
        .unwrap();
    assert_eq!(stream.status().as_u16(), 200);
    let started = std::time::Instant::now();
    running.stop.take().unwrap().send(()).unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(2), &mut running.task)
        .await
        .expect("the server stops within 2 s although a session is open")
        .unwrap();
    assert!(started.elapsed() < std::time::Duration::from_secs(2));
    drop(stream);
}

/// 008 T056: the writing tools give the API's results.
#[tokio::test(flavor = "multi_thread")]
async fn writing_tools_equal_the_api() {
    use offlinegloss_core::test_util::llm::WRITE_TEXT;
    let env = Env::new(common::write_script());
    let running = env.spawn(quick()).await;
    let mut s = Session::open(&running).await;
    let post = |path: &str, body: Value| {
        let req = Running::client().post(running.url(path)).json(&body);
        async move { req.send().await.unwrap().json::<Value>().await.unwrap() }
    };
    for ai in [false, true] {
        let mut got = s
            .call("check_text", json!({"text": WRITE_TEXT, "ai": ai}))
            .await["structuredContent"]
            .clone();
        let parts = if ai {
            json!(["rules", "model"])
        } else {
            json!(["rules"])
        };
        let mut want = post(
            "/v1/write/check",
            json!({"text": WRITE_TEXT, "parts": parts}),
        )
        .await;
        if ai {
            (got["model"]["ms"], want["model"]["ms"]) = (0.into(), 0.into());
        }
        assert_eq!(got, want);
    }
    let mut got = s
        .call(
            "suggest_wordings",
            json!({"text": WRITE_TEXT, "quote": "utilize"}),
        )
        .await["structuredContent"]
        .clone();
    let start = WRITE_TEXT.find("utilize").unwrap();
    let mut want = post(
        "/v1/write/wordings",
        json!({"text": WRITE_TEXT, "start": start, "end": start + 7}),
    )
    .await;
    (got["ms"], want["ms"]) = (0.into(), 0.into());
    assert_eq!(got, want);
}

/// 010 US3 (contracts/mcp-tools.md): `list_sections`, and `only` and `sections` in
/// `check_text`, give what the API gives.
#[tokio::test]
async fn sections_and_choices_equal_the_api() {
    let env = Env::new(common::write_script());
    let running = env.spawn(quick()).await;
    let mut s = Session::open(&running).await;
    let post = |path: &str, body: Value| {
        let req = Running::client().post(running.url(path)).json(&body);
        async move { req.send().await.unwrap().json::<Value>().await.unwrap() }
    };
    let text = "Intro words here.\n\n# Costs\n\nWe utilize the tool.\n\n# Plans\n\nIn order to grow we hire.\n";
    let got = s.call("list_sections", json!({"text": text})).await;
    let want = post("/v1/write/sections", json!({"text": text})).await;
    assert_eq!(got["structuredContent"], want);
    assert!(
        got["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("1  Costs"),
        "{got}"
    );

    let args = json!({"text": text, "only": ["simpler_word", "tone"], "sections": ["costs"]});
    let got = s.call("check_text", args).await;
    let want = post(
        "/v1/write/check",
        json!({"text": text, "only": ["simpler_word", "tone"], "sections": ["costs"]}),
    )
    .await;
    assert_eq!(got["structuredContent"], want);
    assert!(
        got["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Not run: tone (needs_ai)"),
        "{got}"
    );
    let quotes: Vec<&str> = want["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["places"][0]["quote"].as_str().unwrap())
        .collect();
    assert_eq!(quotes, ["utilize"]);
}

/// 011 (contracts/mcp-tools.md): the three tools for any text, and the new arguments of the
/// others, give what the API gives; the text for people says the same in words.
#[tokio::test(flavor = "multi_thread")]
async fn text_tools_equal_the_api() {
    let env = Env::new(common::write_script());
    let running = env.spawn(quick()).await;
    let mut s = Session::open(&running).await;
    let raw = "Мастер пришёл рано утром и сразу начал рабо-\nту в подвале старого дома, где было холодно\n\
               и темно, но света хватало для всех.\n\n42\n\nПотом он закрыл дверь и ушёл домой.\n";
    let long = "Склад открылся в июле. Все товары лежат на складе. На складе есть надписи. Водители \
                выбирают смену. Первая смена начинается в шесть. Водители любят раннюю смену.";
    let mail = format!("Subject: Новости\n\nПрочитайте это.\n\n{long}");
    let org = "* Costs\n\nWe utilize the tool.\n\nWe utilize it again.\n";
    let refuse = json!({"text": raw, "refuse": ["page_number"]});
    let chosen = json!({"text": org, "format": "org", "paragraphs": ["2-2"]});
    for (tool, path, args, says) in [
        (
            "text_structure",
            "text/structure",
            json!({"text": org, "format": "org"}),
            &[
                "Costs\n  1  20 characters  We utilize the tool.",
                "Paragraphs: 2 · headings: 1 · language: en",
            ][..],
        ),
        (
            "text_structure",
            "text/structure",
            json!({"text": raw}),
            &["language: ru"],
        ),
        (
            "repair_text",
            "text/repair",
            json!({"text": raw}),
            &["начал работу в подвале", "join_word: 1", "page_number: 1"],
        ),
        (
            "repair_text",
            "text/repair",
            refuse,
            &["\n42\n", "join_word: 1"],
        ),
        (
            "repair_text",
            "text/repair",
            json!({"text": "We left."}),
            &["This text needs no repair."],
        ),
        (
            "suggest_breaks",
            "text/breaks",
            json!({"text": mail}),
            &["b1  before “Водители выбирают смену", "(paragraph 2)"],
        ),
        (
            "suggest_breaks",
            "text/breaks",
            json!({"text": mail, "paragraphs": [1]}),
            &["No place for a new paragraph"],
        ),
        (
            "list_sections",
            "write/sections",
            json!({"text": org, "format": "org"}),
            &["1  Costs"],
        ),
        (
            "check_text",
            "write/check",
            chosen,
            &["(paragraph 2, under “Costs”): A shorter word"],
        ),
        (
            "check_text",
            "write/check",
            json!({"text": mail}),
            &[
                "“Склад открылся в июле.",
                "…” (paragraph 2): This paragraph has 6 sentences.",
                "A new paragraph could start at “Водители",
                "Only the paragraphs were checked.",
                "language: ru · profile: email",
            ],
        ),
    ] {
        let got = s.call(tool, args.clone()).await;
        assert_ne!(got["isError"], true, "{got}");
        let want: Value = Running::client()
            .post(running.url(&format!("/v1/{path}")))
            .json(&args)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(got["structuredContent"], want, "{tool} {args}");
        let text = got["content"][0]["text"].as_str().unwrap();
        for part in says {
            assert!(text.contains(part), "{tool}: {part}\n{text}");
        }
        assert!(
            !text.contains("(language)") && !(text.contains("grade") && text.contains("language:")),
            "{text}"
        );
    }
    // Org marks are not part of the sentence.
    let args = json!({"text": org, "format": "org", "quote": "utilize the tool"});
    let r = s.call("suggest_wordings", args).await;
    assert_eq!(
        r["structuredContent"]["place"]["quote"], "We utilize the tool.",
        "{r}"
    );

    for (tool, args, why) in [
        (
            "text_structure",
            json!({"text": org, "format": "word"}),
            "format: unknown format 'word'",
        ),
        (
            "suggest_breaks",
            json!({"text": org, "paragraphs": ["x"]}),
            "paragraphs: 'x' is not",
        ),
        (
            "suggest_breaks",
            json!({"text": org, "paragraphs": [9]}),
            "there is no paragraph 9",
        ),
        (
            "repair_text",
            json!({"text": raw, "refuse": ["c99"]}),
            "c99",
        ),
        (
            "check_text",
            json!({"text": mail, "ai": true}),
            "the AI check reads English texts",
        ),
        (
            "check_text",
            json!({"text": org, "paragraphs": [1], "sections": [1]}),
            "not both",
        ),
    ] {
        let r = s.call(tool, args).await;
        assert_eq!(r["isError"], true, "{r}");
        assert_eq!(r["structuredContent"]["error"]["code"], "invalid_input");
        assert!(
            r["content"][0]["text"].as_str().unwrap().contains(why),
            "{r}"
        );
    }
}
