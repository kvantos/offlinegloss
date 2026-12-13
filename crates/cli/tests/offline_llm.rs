//! 002 T043/T053/T069 (FR-024, SC-007): translate, explain and eval make no network
//! connection. Every proxy variable and the model catalog URL point at a local listener
//! that records connection attempts; after the commands it must have seen none.

mod common;

use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use common::Env;
use offlinegloss_core::test_util::llm::{Script, ScriptedTurn};

/// A listener counting accepted connections.
fn trap() -> (String, Arc<AtomicUsize>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    let hits = Arc::new(AtomicUsize::new(0));
    let h = hits.clone();
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            h.fetch_add(1, Ordering::SeqCst);
            drop(s);
        }
    });
    (url, hits)
}

pub fn offline_env() -> (Env, Arc<AtomicUsize>) {
    let (url, hits) = trap();
    let mut e = Env::with_dicts();
    for k in [
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "ALL_PROXY",
        "http_proxy",
        "https_proxy",
        "all_proxy",
    ] {
        e.extra_env.push((k.into(), url.clone()));
    }
    e.extra_env.push(("NO_PROXY".into(), String::new()));
    e.extra_env.push(("no_proxy".into(), String::new()));
    e.model("tiny");
    e.config(&format!(
        "catalog_url = \"{url}/catalog.json\"\n[model]\nactive = \"tiny\"\ncatalog_url = \"{url}/models.json\"\n"
    ));
    (e, hits)
}

#[test]
fn the_trap_notices_network_use() {
    // Guard: `model catalog --refresh` does connect, so the trap would catch a leak.
    let (e, hits) = offline_env();
    e.run(&["model", "catalog", "--refresh"]);
    assert!(hits.load(Ordering::SeqCst) > 0);
}

#[test]
fn translate_makes_no_connection() {
    let (e, hits) = offline_env();
    e.set_script(&Script::turns(vec![ScriptedTurn::text(&["I am reading."])]));
    let (code, out, err) = e.run(&["translate", "--to", "en", "Я читаю."]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "I am reading.\n");
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert_eq!(hits.load(Ordering::SeqCst), 0);
}

#[test]
fn explain_makes_no_connection() {
    let (e, hits) = offline_env();
    e.set_script(&Script::turns(vec![ScriptedTurn::text(&[
        r#"{"lemma": "книга", "pos": "noun", "pronunciation": "", "meaning_in_context": "",
           "senses": ["book"], "examples": [], "notes": ""}"#,
    ])]));
    let (code, out, err) = e.run(&["explain", "книгами"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("1. book"));
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert_eq!(hits.load(Ordering::SeqCst), 0);
}

#[test]
fn eval_makes_no_connection() {
    let (e, hits) = offline_env();
    e.set_script(&offlinegloss_core::test_util::llm::eval_script());
    let out = e.t.dir.path().join("eval-out");
    let (code, _, err) = e.run(&["eval", "--limit", "1", "--out", out.to_str().unwrap()]);
    assert_eq!(code, 0, "{err}");
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert_eq!(hits.load(Ordering::SeqCst), 0);
}

/// 007 T033 (FR-012, SC-006): a translation-only model translates without the network.
#[test]
fn translation_model_makes_no_connection() {
    let (e, hits) = offline_env();
    e.translation_model("transl");
    e.set_script(&Script::turns(vec![ScriptedTurn::text(&[
        " I am reading.",
    ])]));
    let (code, out, err) = e.run(&["translate", "--to", "en", "Я читаю."]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "I am reading.\n");
    assert!(err.contains("· transl"), "{err}");
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert_eq!(hits.load(Ordering::SeqCst), 0);
}
