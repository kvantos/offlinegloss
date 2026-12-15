//! 003 T021: recorded v1 requests are still accepted and their answers still contain every
//! recorded field with the same type (SC-010). New fields and events may appear; nothing
//! recorded may go away. The recordings are in `tests/fixtures/v1/`; never edit a
//! recorded field away, only add new recordings.

mod common;

use axum::body::Body;
use axum::http::{Method, Request, header};
use common::*;
use serde_json::Value;

fn fixtures() -> Vec<(String, Value)> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v1");
    let mut out: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .map(|p| {
            let v = serde_json::from_str(&std::fs::read_to_string(&p).unwrap())
                .unwrap_or_else(|e| panic!("{}: {e}", p.display()));
            (p.file_name().unwrap().to_string_lossy().into_owned(), v)
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn request(f: &Value) -> Request<Body> {
    let r = &f["request"];
    let token = r["token"].as_str().unwrap_or(TOKEN);
    let mut b = Request::builder()
        .method(Method::from_bytes(r["method"].as_str().unwrap().as_bytes()).unwrap())
        .uri(r["path"].as_str().unwrap())
        .header(header::HOST, "127.0.0.1:7737")
        .header(header::AUTHORIZATION, format!("Bearer {token}"));
    match r.get("body") {
        Some(body) => {
            b = b.header(header::CONTENT_TYPE, "application/json");
            b.body(Body::from(body.to_string())).unwrap()
        }
        None => b.body(Body::empty()).unwrap(),
    }
}

/// Every recorded field is present in `actual` with the same JSON type; error codes and
/// event states keep their values.
fn contains(path: &str, recorded: &Value, actual: &Value) -> Result<(), String> {
    let same_type = std::mem::discriminant(recorded) == std::mem::discriminant(actual);
    if !same_type {
        return Err(format!("{path}: recorded {recorded}, got {actual}"));
    }
    match (recorded, actual) {
        (Value::Object(r), Value::Object(a)) => {
            for (k, rv) in r {
                let av = a
                    .get(k)
                    .ok_or_else(|| format!("{path}.{k}: recorded field is gone"))?;
                if matches!(k.as_str(), "code" | "state" | "kind") && rv != av {
                    return Err(format!("{path}.{k}: recorded {rv}, got {av}"));
                }
                contains(&format!("{path}.{k}"), rv, av)?;
            }
        }
        (Value::Array(r), Value::Array(a)) => {
            if let (Some(r0), Some(a0)) = (r.first(), a.first()) {
                contains(&format!("{path}[0]"), r0, a0)?;
            }
        }
        _ => {}
    }
    Ok(())
}

#[test]
fn contains_allows_additions_only() {
    use serde_json::json;
    let rec = json!({"a": 1, "b": {"code": "busy"}, "c": [{"x": "s"}]});
    assert!(
        contains(
            "",
            &rec,
            &json!({"a": 2, "b": {"code": "busy", "n": 1}, "c": [{"x": "t", "y": 1}], "d": 0})
        )
        .is_ok()
    );
    assert!(contains("", &rec, &json!({"a": 2, "b": {"code": "busy"}, "c": [{}]})).is_err());
    assert!(contains("", &rec, &json!({"a": "2", "b": {"code": "busy"}, "c": []})).is_err());
    assert!(contains("", &rec, &json!({"a": 2, "b": {"code": "memory"}, "c": []})).is_err());
}

#[tokio::test]
async fn recorded_v1_exchanges_still_work() {
    let all = fixtures();
    assert!(all.len() >= 10, "only {} recordings", all.len());
    for (name, f) in &all {
        let e = Env::new(script());
        let r = send(&e.router(), request(f)).await;
        assert_eq!(
            u64::from(r.status.as_u16()),
            f["status"].as_u64().unwrap(),
            "{name}: {}",
            r.text()
        );
        if let Some(recorded) = f.get("response")
            && let Err(d) = contains("", recorded, &r.json())
        {
            panic!("{name}: {d}\n{}", r.text());
        }
        if let Some(events) = f.get("events") {
            let sent = r.events();
            let mut at = 0;
            for ev in events.as_array().unwrap() {
                let (rec_name, rec_data) = (ev[0].as_str().unwrap(), &ev[1]);
                // The recorded events come in this order, possibly with new ones between.
                let found = sent[at..]
                    .iter()
                    .position(|(n, d)| n == rec_name && contains("", rec_data, d).is_ok())
                    .unwrap_or_else(|| {
                        panic!("{name}: event {rec_name} {rec_data} missing\n{}", r.text())
                    });
                at += found + 1;
            }
        }
    }
}
