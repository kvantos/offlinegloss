//! 003 T020: every example in `docs/api.md` runs against the router (research R12, SC-002).
//!
//! An example is an HTML comment `<!-- example: <name> [status=<code>] -->`, a fenced `sh`
//! block with one `curl` command, then a fenced `json` block (the response) or `text` block
//! (an event stream). The command is sent to the in-process router with the scripted
//! engine and the fixture dictionaries, each example in a fresh data directory. A JSON
//! response must have the same keys and value types as the documented one (an object
//! with a `"…"` key may have more keys), and the same values for the keys in [`STABLE`]. An
//! event stream must have the documented event names in the same order (repeated `status`
//! and `delta` events count once).

mod common;

use axum::body::Body;
use axum::http::{Method, Request, header};
use common::*;
use offlinegloss_core::test_util::llm::{Script, ScriptedRule, ScriptedTurn, write_rules};
use serde_json::Value;

/// Keys whose documented values must match exactly; other values only by type.
const STABLE: &[&str] = &[
    "status",
    "api_version",
    "code",
    "from",
    "to",
    "lang",
    "detected",
    "detected_lang",
    "detected_from",
    "backed_by_dictionary",
    "operations",
    "languages",
    "state",
    "prefix",
    "query",
    "word",
    "context",
    "text",
    "lemma",
    "pos",
    "parts",
    "notes",
];

const DOC: &str = include_str!("../../../docs/api.md");

/// The explanation the documentation shows.
const EXPLANATION: &str = r#"{"lemma":"книга","pos":"noun","pronunciation":"кни́гами","meaning_in_context":"books (instrumental: 'with books')","senses":["book"],"examples":[{"source":"Я читаю книгу.","translation":"I am reading a book."}],"notes":"Instrumental plural of книга."}"#;

/// The replacements the documentation shows.
const REPLACEMENTS: &str =
    r#"{"results":[{"text":"matter","register":"neutral","sentence":"We discussed the matter."}]}"#;

fn doc_script() -> Script {
    let mut rules = vec![ScriptedRule {
        contains: "книгами".into(),
        seq2seq: false,
        turn: ScriptedTurn::text(&[EXPLANATION]),
    }];
    // Before the writing check's rules: both prompts start "You help a writer".
    rules.push(ScriptedRule {
        contains: "We discussed the issue.".into(),
        seq2seq: false,
        turn: ScriptedTurn::text(&[REPLACEMENTS]),
    });
    rules.extend(write_rules());
    Script {
        rules,
        fallback: Some(ScriptedTurn::text(&["我在", "读书。"])),
        ..Script::default()
    }
}

#[derive(Debug)]
struct Example {
    name: String,
    status: u16,
    command: String,
    kind: String,
    expected: String,
}

/// The fenced block starting at or after `from`: (info string, content, end offset).
fn fence(doc: &str, from: usize) -> Option<(String, String, usize)> {
    let start = from + doc[from..].find("```")?;
    let info_end = start + doc[start..].find('\n')?;
    let info = doc[start + 3..info_end].trim().to_owned();
    let close = info_end + doc[info_end..].find("\n```")?;
    let content = doc[info_end + 1..close].to_owned();
    Some((info, content, close + 4))
}

fn examples() -> Vec<Example> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(i) = DOC[at..].find("<!-- example:") {
        let start = at + i;
        let end = start + DOC[start..].find("-->").expect("closed comment");
        let mut words = DOC[start + "<!-- example:".len()..end].split_whitespace();
        let name = words.next().expect("example name").to_owned();
        let status = words
            .find_map(|w| w.strip_prefix("status="))
            .map_or(200, |s| s.parse().expect("status number"));
        let (lang, command, next) = fence(DOC, end).expect("command block");
        assert_eq!(lang, "sh", "{name}: the command block must be `sh`");
        let (kind, expected, next) = fence(DOC, next).expect("response block");
        assert!(
            kind == "json" || kind == "text",
            "{name}: response block must be json or text"
        );
        out.push(Example {
            name,
            status,
            command,
            kind,
            expected,
        });
        at = next;
    }
    out
}

/// Splits a shell command into words: single and double quotes, `\` line continuations,
/// `$TOKEN` replaced by the test token.
fn shell_words(cmd: &str) -> Vec<String> {
    let cmd = cmd.replace("\\\n", " ");
    let mut words = Vec::new();
    let mut cur = String::new();
    let mut in_word = false;
    let mut chars = cmd.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                in_word = true;
                for c in chars.by_ref() {
                    if c == '\'' {
                        break;
                    }
                    cur.push(c);
                }
            }
            '"' => {
                in_word = true;
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' => cur.push(chars.next().unwrap_or('\\')),
                        _ => cur.push(c),
                    }
                }
            }
            c if c.is_whitespace() => {
                if in_word {
                    words.push(std::mem::take(&mut cur));
                    in_word = false;
                }
            }
            c => {
                in_word = true;
                cur.push(c);
            }
        }
    }
    if in_word {
        words.push(cur);
    }
    words
        .into_iter()
        .map(|w| w.replace("$TOKEN", TOKEN))
        .collect()
}

fn percent_encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// The request a `curl` command sends.
fn request(ex: &Example) -> Request<Body> {
    let words = shell_words(&ex.command);
    assert_eq!(words[0], "curl", "{}: one curl command", ex.name);
    let mut method = None;
    let mut url = None;
    let mut headers = Vec::new();
    let mut data: Option<String> = None;
    let mut get_params = Vec::new();
    let mut as_get = false;
    let mut it = words[1..].iter();
    while let Some(w) = it.next() {
        match w.as_str() {
            "-s" | "-sS" | "-N" | "--no-buffer" | "--silent" | "-S" => {}
            "-G" | "--get" => as_get = true,
            "-X" | "--request" => method = Some(it.next().unwrap().clone()),
            "-H" | "--header" => {
                let h = it.next().unwrap();
                let (k, v) = h.split_once(':').unwrap();
                headers.push((k.trim().to_owned(), v.trim().to_owned()));
            }
            "-d" | "--data" | "--data-raw" => data = Some(it.next().unwrap().clone()),
            "--data-urlencode" => {
                let (k, v) = it.next().unwrap().split_once('=').unwrap();
                get_params.push(format!("{k}={}", percent_encode(v)));
            }
            w if w.starts_with("http://") => url = Some(w.to_owned()),
            other => panic!("{}: unsupported curl option {other}", ex.name),
        }
    }
    let url = url.unwrap_or_else(|| panic!("{}: no URL", ex.name));
    let path = url
        .strip_prefix("http://127.0.0.1:7737")
        .unwrap_or_else(|| panic!("{}: use http://127.0.0.1:7737", ex.name));
    let mut path = path.to_owned();
    if !get_params.is_empty() {
        assert!(as_get, "{}: --data-urlencode needs -G", ex.name);
        path.push(if path.contains('?') { '&' } else { '?' });
        path.push_str(&get_params.join("&"));
    }
    let method = match method {
        Some(m) => Method::from_bytes(m.as_bytes()).unwrap(),
        None if data.is_some() && !as_get => Method::POST,
        None => Method::GET,
    };
    let mut b = Request::builder()
        .method(method)
        .uri(path)
        .header(header::HOST, "127.0.0.1:7737");
    for (k, v) in headers {
        b = b.header(k, v);
    }
    b.body(data.map_or_else(Body::empty, Body::from)).unwrap()
}

/// Compares `actual` with the documented `doc` value; returns the first difference.
fn compare(path: &str, doc: &Value, actual: &Value, key: Option<&str>) -> Result<(), String> {
    let kind = |v: &Value| match v {
        Value::Null => "null",
        Value::Bool(_) => "bool",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    };
    if kind(doc) != kind(actual) {
        return Err(format!(
            "{path}: documented {}, got {}",
            kind(doc),
            kind(actual)
        ));
    }
    if key.is_some_and(|k| STABLE.contains(&k)) && !doc.is_object() && doc != actual {
        return Err(format!("{path}: documented {doc}, got {actual}"));
    }
    match (doc, actual) {
        (Value::Object(d), Value::Object(a)) => {
            let open = d.contains_key("…");
            for (k, dv) in d {
                if k == "…" {
                    continue;
                }
                let av = a
                    .get(k)
                    .ok_or_else(|| format!("{path}.{k}: documented but missing"))?;
                compare(&format!("{path}.{k}"), dv, av, Some(k))?;
            }
            if !open && let Some(k) = a.keys().find(|k| !d.contains_key(*k)) {
                return Err(format!("{path}.{k}: returned but not documented"));
            }
        }
        (Value::Array(d), Value::Array(a)) => {
            if let Some(d0) = d.first() {
                let a0 = a
                    .first()
                    .ok_or_else(|| format!("{path}: documented items, got none"))?;
                compare(&format!("{path}[0]"), d0, a0, key)?;
            }
        }
        _ => {}
    }
    Ok(())
}

#[test]
fn shell_words_handle_quotes_and_continuations() {
    assert_eq!(
        shell_words("curl -s \\\n  -H \"Authorization: Bearer $TOKEN\" -d '{\"a\": 1}'"),
        [
            "curl",
            "-s",
            "-H",
            &format!("Authorization: Bearer {TOKEN}"),
            "-d",
            "{\"a\": 1}"
        ]
    );
}

#[test]
fn compare_checks_keys_types_and_stable_values() {
    use serde_json::json;
    let doc = json!({"code": "busy", "message": "x", "n": 1, "o": {"…": "…", "a": "s"}});
    assert!(
        compare(
            "",
            &doc,
            &json!({"code": "busy", "message": "y", "n": 2, "o": {"a": "t", "b": 1}}),
            None
        )
        .is_ok()
    );
    assert!(
        compare(
            "",
            &doc,
            &json!({"code": "memory", "message": "y", "n": 2, "o": {"a": "t"}}),
            None
        )
        .is_err()
    );
    assert!(
        compare(
            "",
            &doc,
            &json!({"code": "busy", "message": "y", "n": "2", "o": {"a": "t"}}),
            None
        )
        .is_err()
    );
    assert!(
        compare(
            "",
            &doc,
            &json!({"code": "busy", "message": "y", "n": 2, "o": {"a": "t"}, "extra": 1}),
            None
        )
        .is_err()
    );
}

#[tokio::test]
async fn every_example_in_api_md_matches_the_server() {
    let all = examples();
    assert!(all.len() >= 12, "only {} examples found", all.len());
    let mut names = std::collections::HashSet::new();
    for ex in &all {
        assert!(
            names.insert(ex.name.clone()),
            "duplicate example {}",
            ex.name
        );
        let e = Env::new(doc_script());
        offlinegloss_core::test_util::install_phrase_fixtures(&e.data.paths).unwrap();
        let r = send(&e.router(), request(ex)).await;
        assert_eq!(
            r.status.as_u16(),
            ex.status,
            "{}: status; body: {}",
            ex.name,
            r.text()
        );
        if ex.kind == "json" {
            let doc: Value = serde_json::from_str(&ex.expected)
                .unwrap_or_else(|err| panic!("{}: documented JSON does not parse: {err}", ex.name));
            let actual = r.json();
            if let Err(diff) = compare("", &doc, &actual, None) {
                panic!(
                    "{}: {diff}\nactual response:\n{}",
                    ex.name,
                    serde_json::to_string_pretty(&actual).unwrap()
                );
            }
        } else {
            let want: Vec<String> = event_names(&parse_sse(&ex.expected));
            let got = event_names(&r.events());
            assert_eq!(
                got,
                want,
                "{}: events\nactual stream:\n{}",
                ex.name,
                r.text()
            );
            // Each documented event has the shape of one sent event of that name.
            let sent = r.events();
            for (name, doc) in parse_sse(&ex.expected) {
                let diffs: Vec<String> = sent
                    .iter()
                    .filter(|(n, _)| *n == name)
                    .filter_map(|(_, actual)| compare(&name, &doc, actual, None).err())
                    .collect();
                let count = sent.iter().filter(|(n, _)| *n == name).count();
                if diffs.len() == count {
                    panic!(
                        "{}: {}\nactual stream:\n{}",
                        ex.name,
                        diffs.join("; "),
                        r.text()
                    );
                }
            }
        }
    }
}
