//! 003 T041: `offlinegloss mcp` over stdio, spoken to as an AI host would (JSON-RPC lines):
//! tools and schemas, results equal to the HTTP API, error results, the server backend,
//! one generation at a time, cancellation (contracts/mcp-tools.md; research R3, R8).

mod common;

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use common::{Env, Served, client, http, wait_exit};
use offlinegloss_core::test_util::llm::{Script, ScriptedRule, ScriptedTurn};
use serde_json::{Value, json};

const EXPLANATION: &str = r#"{"lemma":"книга","pos":"noun","pronunciation":null,"meaning_in_context":null,"senses":["book"],"examples":[],"notes":null}"#;

/// Explains книгами; translates "медленно" slowly (300 × 20 ms), everything else at once.
fn script() -> Script {
    let slow: Vec<&str> = std::iter::repeat_n("字", 300).collect();
    Script {
        rules: vec![
            ScriptedRule {
                contains: "книгами".into(),
                seq2seq: false,
                turn: ScriptedTurn::text(&[EXPLANATION]),
            },
            ScriptedRule {
                contains: "медленно".into(),
                seq2seq: false,
                turn: ScriptedTurn::slow(&slow, 20),
            },
        ],
        fallback: Some(ScriptedTurn::text(&["我在", "读书。"])),
        ..Script::default()
    }
}

fn env_with_model() -> Env {
    let e = Env::with_dicts();
    e.model("gen");
    e.set_script(&script());
    e
}

/// A running `offlinegloss mcp`, after `initialize`.
struct Host {
    child: Child,
    stdin: Option<ChildStdin>,
    rx: mpsc::Receiver<Value>,
    /// Messages read while waiting for something else (notifications, other answers).
    seen: Vec<Value>,
    next_id: i64,
}

impl Host {
    fn start(env: &Env, args: &[&str]) -> Self {
        let mut a = vec!["mcp"];
        a.extend_from_slice(args);
        let mut child = env.spawn(&a);
        let stdin = child.stdin.take();
        let out = child.stdout.take().unwrap();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines() {
                let Ok(line) = line else { break };
                let v: Value = serde_json::from_str(&line)
                    .unwrap_or_else(|e| panic!("stdout is not JSON-RPC ({e}): {line}"));
                if tx.send(v).is_err() {
                    break;
                }
            }
        });
        let mut h = Self {
            child,
            stdin,
            rx,
            seen: Vec::new(),
            next_id: 1,
        };
        let init = h.request(
            "initialize",
            json!({
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": {"name": "test-host", "version": "1"}
            }),
        );
        assert_eq!(
            init["result"]["serverInfo"]["name"], "offlinegloss",
            "{init}"
        );
        assert_eq!(
            init["result"]["serverInfo"]["version"],
            env!("CARGO_PKG_VERSION")
        );
        h.notify("notifications/initialized", json!({}));
        h
    }

    fn send(&mut self, v: &Value) {
        let stdin = self.stdin.as_mut().unwrap();
        writeln!(stdin, "{v}").unwrap();
        stdin.flush().unwrap();
    }

    fn notify(&mut self, method: &str, params: Value) {
        self.send(&json!({"jsonrpc": "2.0", "method": method, "params": params}));
    }

    /// Sends a request without waiting; returns its id.
    fn start_request(&mut self, method: &str, params: Value) -> i64 {
        let id = self.next_id;
        self.next_id += 1;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        id
    }

    /// The answer to request `id` (within 15 s).
    fn answer(&mut self, id: i64) -> Value {
        self.wait_for(|m| m["id"] == id && m.get("method").is_none())
    }

    fn wait_for(&mut self, pred: impl Fn(&Value) -> bool) -> Value {
        if let Some(i) = self.seen.iter().position(&pred) {
            return self.seen.remove(i);
        }
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let m = self
                .rx
                .recv_timeout(left)
                .unwrap_or_else(|_| panic!("no matching message; seen {:#?}", self.seen));
            if pred(&m) {
                return m;
            }
            self.seen.push(m);
        }
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.start_request(method, params);
        self.answer(id)
    }

    /// `tools/call`; returns the result object.
    fn call(&mut self, tool: &str, args: Value) -> Value {
        let r = self.request("tools/call", json!({"name": tool, "arguments": args}));
        r.get("result")
            .cloned()
            .unwrap_or_else(|| panic!("no result: {r}"))
    }

    /// Closes stdin and waits for the exit code.
    fn close(mut self) -> i32 {
        drop(self.stdin.take());
        wait_exit(&mut self.child, Duration::from_secs(10))
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn structured(r: &Value) -> &Value {
    &r["structuredContent"]
}

fn text(r: &Value) -> &str {
    r["content"][0]["text"].as_str().unwrap()
}

fn is_error(r: &Value) -> bool {
    r["isError"] == true
}

fn error_code(r: &Value) -> &str {
    assert!(is_error(r), "expected an error result: {r}");
    r["structuredContent"]["error"]["code"].as_str().unwrap()
}

fn without_ms(mut v: Value) -> Value {
    if let Some(m) = v.as_object_mut() {
        m.remove("ms");
    }
    v
}

#[test]
fn tools_and_schemas() {
    let env = env_with_model();
    let mut h = Host::start(&env, &[]);
    let list = h.request("tools/list", json!({}));
    let tools = list["result"]["tools"].as_array().unwrap();
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names.len(), 12, "{names:?}");
    for n in [
        "lookup",
        "suggest",
        "translate",
        "explain",
        "check_text",
        "suggest_wordings",
        "find_phrases",
        "text_structure",
        "repair_text",
        "suggest_breaks",
        "info",
    ] {
        assert!(names.contains(&n), "{names:?}");
    }
    let tool = |n: &str| tools.iter().find(|t| t["name"] == n).unwrap().clone();
    for t in tools {
        assert!(
            t["description"].as_str().unwrap().len() > 40,
            "{}",
            t["name"]
        );
        assert_eq!(t["annotations"]["readOnlyHint"], true, "{t}");
        assert_eq!(t["annotations"]["openWorldHint"], false, "{t}");
        assert_eq!(t["inputSchema"]["type"], "object", "{t}");
    }
    let lookup = tool("lookup");
    assert!(
        lookup["description"]
            .as_str()
            .unwrap()
            .contains("книгами → книга")
    );
    assert_eq!(lookup["inputSchema"]["required"], json!(["q"]));
    let props = &lookup["inputSchema"]["properties"];
    assert!(props["q"]["description"].is_string());
    assert!(
        props["lang"].to_string().contains("\"zh\""),
        "{}",
        props["lang"]
    );
    let translate = tool("translate");
    let mut required: Vec<&str> = translate["inputSchema"]["required"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    required.sort_unstable();
    assert_eq!(required, ["text", "to"]);
    assert_eq!(tool("explain")["inputSchema"]["required"], json!(["word"]));
    let check = tool("check_text");
    assert_eq!(check["inputSchema"]["required"], json!(["text"]));
    let description = check["description"].as_str().unwrap();
    assert!(
        description.contains("do not apply it without asking"),
        "{description}"
    );
    // 011: they suggest and never change a file, and Org text must be named.
    for n in ["text_structure", "repair_text", "suggest_breaks"] {
        let t = tool(n);
        assert_eq!(t["inputSchema"]["required"], json!(["text"]), "{t}");
        let d = t["description"].as_str().unwrap();
        assert!(d.contains("format=org") && d.contains("no model"), "{d}");
        assert!(d.contains("hanges nothing") || d.contains("uggest"), "{d}");
        assert!(t["inputSchema"].to_string().contains("\"org\""), "{t}");
    }
    assert_eq!(h.close(), 0, "exits 0 when stdin closes");
}

#[test]
fn results_equal_the_http_api() {
    let s = Served::start(&script(), &[]);
    // `mcp --local` over the server's own data dir, so both see the same dictionaries,
    // model and settings.
    let mut h = Host::start(&s.env, &["--local"]);
    let token = Some(s.token.as_str());
    let get = |path: &str| {
        let (status, body) = http(s.port, "GET", path, token, None);
        assert_eq!(status, 200, "{path}: {body}");
        serde_json::from_str::<Value>(&body).unwrap()
    };
    let post = |path: &str, body: &Value| {
        let (status, body) = http(s.port, "POST", path, token, Some(&body.to_string()));
        assert_eq!(status, 200, "{path}: {body}");
        serde_json::from_str::<Value>(&body).unwrap()
    };

    let r = h.call("lookup", json!({"q": "книгами"}));
    assert!(!is_error(&r), "{r}");
    assert_eq!(
        structured(&r),
        &get("/v1/dict/lookup?q=%D0%BA%D0%BD%D0%B8%D0%B3%D0%B0%D0%BC%D0%B8")
    );
    assert!(text(&r).contains("книгами → книга"), "{}", text(&r));

    let r = h.call("suggest", json!({"q": "кни", "limit": 5}));
    assert_eq!(
        structured(&r),
        &get("/v1/dict/suggest?q=%D0%BA%D0%BD%D0%B8&limit=5")
    );
    assert_eq!(
        text(&r).lines().count(),
        structured(&r)["suggestions"].as_array().unwrap().len()
    );

    let args = json!({"text": "Я читаю книгу.", "to": "zh"});
    let r = h.call("translate", args.clone());
    assert!(!is_error(&r), "{r}");
    assert_eq!(
        without_ms(structured(&r).clone()),
        without_ms(post("/v1/translate", &args))
    );
    assert!(text(&r).starts_with("我在读书。\n\n(gen, "), "{}", text(&r));

    let args = json!({"word": "книгами", "context": "Он пришёл домой с книгами.", "lang": "en"});
    let r = h.call("explain", args.clone());
    assert!(!is_error(&r), "{r}");
    assert_eq!(structured(&r), &post("/v1/explain", &args));
    let t = text(&r);
    assert!(t.contains("книгами → книга"), "{t}");
    assert!(t.contains("── AI explanation (gen) ──"), "{t}");
    assert!(t.contains("1. book"), "{t}");

    let r = h.call("info", json!({}));
    assert_eq!(structured(&r), &get("/v1/info"));
    assert!(
        text(&r).contains("Models: gen (explain, translate)"),
        "{}",
        text(&r)
    );
}

#[test]
fn bad_arguments_are_error_results_naming_the_argument() {
    let env = env_with_model();
    let mut h = Host::start(&env, &[]);

    // Missing required argument: rmcp's own error result names the field.
    let r = h.call("lookup", json!({}));
    assert!(is_error(&r), "{r}");
    assert!(text(&r).contains("`q`"), "{r}");

    let r = h.call("translate", json!({"text": "hi", "to": "de"}));
    assert_eq!(error_code(&r), "invalid_input");
    let msg = r["structuredContent"]["error"]["message"].as_str().unwrap();
    assert!(msg.starts_with("to: unknown language 'de'"), "{msg}");
    assert!(text(&r).contains(msg), "the message is also the text: {r}");

    let r = h.call("lookup", json!({"q": "книга", "limit": 99}));
    assert_eq!(error_code(&r), "invalid_input");
    assert!(text(&r).contains("limit"), "{r}");

    let r = h.call("explain", json!({"word": "  "}));
    assert_eq!(error_code(&r), "invalid_input");

    let r = h.call("translate", json!({"text": "x".repeat(10_001), "to": "zh"}));
    assert_eq!(error_code(&r), "invalid_input");
    assert!(text(&r).contains("text:"), "{r}");
}

#[test]
fn no_model_is_model_needed_while_lookup_works() {
    let env = Env::with_dicts();
    env.set_script(&script());
    let mut h = Host::start(&env, &[]);
    let r = h.call("translate", json!({"text": "Я читаю книгу.", "to": "zh"}));
    assert_eq!(error_code(&r), "model_needed");
    let r = h.call("explain", json!({"word": "книгами"}));
    assert_eq!(error_code(&r), "model_needed");
    let r = h.call("lookup", json!({"q": "книга"}));
    assert!(!is_error(&r), "{r}");
    assert!(!structured(&r)["hits"].as_array().unwrap().is_empty());
}

#[test]
fn with_a_server_set_translate_runs_there() {
    let mut s = Served::start(&script(), &[]);
    let c = client(Some(&s));
    let mut h = Host::start(&c, &[]);
    let r = h.call("translate", json!({"text": "Я читаю книгу.", "to": "zh"}));
    assert!(!is_error(&r), "{r}");
    assert_eq!(structured(&r)["text"], "我在读书。");
    s.lines.wait_for("translate 200");
    // Lookups stay on this machine's dictionaries.
    let r = h.call("lookup", json!({"q": "книга"}));
    assert!(!is_error(&r), "{r}");
    // The server gone: an error result, the session goes on.
    s.stop();
    let r = h.call("translate", json!({"text": "Я читаю книгу.", "to": "zh"}));
    assert_eq!(error_code(&r), "engine_unavailable");
    assert!(text(&r).contains("is unreachable"), "{r}");
    assert_eq!(h.close(), 0);
}

#[test]
fn generations_never_run_in_parallel() {
    let env = env_with_model();
    env.run(&["config", "set", "server.queue_wait_secs", "0"]);
    let mut h = Host::start(&env, &[]);
    let call = |text: &str| json!({"name": "translate", "arguments": {"text": text, "to": "zh"}});
    let first = h.start_request("tools/call", call("Я читаю медленно."));
    // Wait until the first one generates (progress needs a token: use a lookup round trip
    // as a pause instead, then a moment for the model to load).
    let _ = h.call("lookup", json!({"q": "книга"}));
    std::thread::sleep(Duration::from_millis(300));
    let second = h.start_request("tools/call", call("Я читаю книгу."));
    let r = h.answer(second)["result"].clone();
    assert_eq!(error_code(&r), "busy");
    assert!(
        r["structuredContent"]["error"]["message"]
            .as_str()
            .unwrap()
            .contains("try again in 5 seconds")
    );
    let r = h.answer(first)["result"].clone();
    assert!(!is_error(&r), "{r}");
    assert_eq!(
        r["structuredContent"]["text"]
            .as_str()
            .unwrap()
            .chars()
            .count(),
        300
    );
}

#[test]
fn cancellation_stops_the_generation() {
    let env = env_with_model();
    env.run(&["config", "set", "server.queue_wait_secs", "0"]);
    let mut h = Host::start(&env, &[]);
    let id = h.start_request(
        "tools/call",
        json!({
            "name": "translate",
            "arguments": {"text": "Я читаю медленно.", "to": "zh"},
            "_meta": {"progressToken": "p1"}
        }),
    );
    // Progress arrives while it generates.
    let p = h.wait_for(|m| {
        m["method"] == "notifications/progress"
            && m["params"]["progressToken"] == "p1"
            && m["params"]["message"]
                .as_str()
                .is_some_and(|s| s.contains("characters translated"))
    });
    assert!(p["params"]["progress"].as_f64().unwrap() > 0.0, "{p}");
    let started = Instant::now();
    h.notify(
        "notifications/cancelled",
        json!({"requestId": id, "reason": "user stopped"}),
    );
    // The model is free again soon: with no queue wait, a new call is not `busy`.
    loop {
        let r = h.call("translate", json!({"text": "Я читаю книгу.", "to": "zh"}));
        if !is_error(&r) {
            assert_eq!(structured(&r)["text"], "我在读书。");
            break;
        }
        assert_eq!(error_code(&r), "busy");
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "the cancelled generation still holds the model"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    // 300 × 20 ms would take 6 s.
    assert!(started.elapsed() < Duration::from_secs(1));
}

#[test]
fn stdout_carries_only_the_protocol() {
    // A tight-memory warning or the server note would go to stderr; stdout lines are all
    // JSON-RPC (the reader thread panics otherwise).
    let s = Served::start(&script(), &[]);
    let c = client(Some(&s));
    let mut h = Host::start(&c, &[]);
    let r = h.call("info", json!({}));
    assert!(!is_error(&r), "{r}");
    let code = h.close();
    assert_eq!(code, 0);
}

/// 008 T056: instant without a model; the words to replace must be in the text.
#[test]
fn writing_tools_without_a_model() {
    let env = Env::with_dicts();
    let mut h = Host::start(&env, &[]);
    let r = h.call("check_text", json!({"text": "We utilize it."}));
    assert!(!is_error(&r), "{r}");
    assert!(
        text(&r).starts_with("1. simpler word “utilize”: "),
        "{}",
        text(&r)
    );
    assert!(text(&r).contains("Suggestions: use"), "{}", text(&r));
    assert!(text(&r).contains("sentences: 1"), "{}", text(&r));
    assert!(structured(&r).get("text").is_none());

    // The model part fails, the findings stay.
    let r = h.call("check_text", json!({"text": "We utilize it.", "ai": true}));
    assert!(!is_error(&r), "{r}");
    assert_eq!(structured(&r)["model"]["error"]["code"], "model_needed");
    assert!(text(&r).contains("The AI check failed: "), "{}", text(&r));

    for (tool, args, field) in [
        ("check_text", json!({"text": ""}), "text:"),
        (
            "check_text",
            json!({"text": "We left.", "intent": "memo"}),
            "intent:",
        ),
        (
            "suggest_wordings",
            json!({"text": "We left.", "quote": "banana"}),
            "quote:",
        ),
    ] {
        let r = h.call(tool, args);
        assert_eq!(error_code(&r), "invalid_input");
        assert!(text(&r).contains(field), "{r}");
    }
    let r = h.call(
        "suggest_wordings",
        json!({"text": "We left.", "quote": "left"}),
    );
    assert_eq!(error_code(&r), "model_needed");
    // The settings of this machine count.
    drop(h);
    env.run(&["config", "set", "write.off", "simpler_word"]);
    let mut h = Host::start(&env, &[]);
    let r = h.call("check_text", json!({"text": "We utilize it."}));
    assert!(text(&r).contains("off: simpler word"), "{}", text(&r));
}

/// 009 T048: `find_phrases` answers like `phrase --json`; without `ai` it needs no model.
#[test]
fn find_phrases_without_and_with_the_model() {
    let env = Env::with_dicts();
    offlinegloss_core::test_util::install_phrase_fixtures(&env.t.paths).unwrap();
    let mut h = Host::start(&env, &[]);
    let r = h.call("find_phrases", json!({"query": "issue"}));
    assert!(!is_error(&r), "{r}");
    let (code, cli) = env.json(&["phrase", "issue", "--json"]);
    assert_eq!(code, 0);
    assert_eq!(structured(&r), &cli);
    assert!(text(&r).starts_with("synonym:\n"), "{}", text(&r));
    assert!(text(&r).contains("- matter — unknown"), "{}", text(&r));

    let r = h.call(
        "find_phrases",
        json!({"query": "request", "register": "formal"}),
    );
    assert!(text(&r).contains("[Polite request]"), "{}", text(&r));
    assert!(!text(&r).contains("— neutral"), "{}", text(&r));

    // The model part fails, the offline results stay.
    let r = h.call("find_phrases", json!({"query": "issue", "ai": true}));
    assert!(!is_error(&r), "{r}");
    assert_eq!(structured(&r)["model"]["error"]["code"], "model_needed");
    assert!(text(&r).contains("the model part failed: "), "{}", text(&r));

    for (args, field) in [
        (json!({"query": "issue", "kinds": ["simile"]}), "kinds:"),
        (json!({"query": "issue", "register": "casual"}), "register:"),
        (
            json!({"query": "topic", "sentence": "We discussed the issue."}),
            "not in the sentence",
        ),
    ] {
        let r = h.call("find_phrases", args);
        assert_eq!(error_code(&r), "invalid_input");
        assert!(text(&r).contains(field), "{r}");
    }
}
