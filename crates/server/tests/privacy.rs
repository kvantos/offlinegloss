//! 003 T019: the server keeps no request text: after a session with marker strings in
//! text, word, context, queries and results, the markers appear in no file under the data
//! directory and not in the request log (SC-007, FR-007). 010: also headings, chosen sections
//! and the events of a long check (FR-029).

mod common;

use std::path::Path;

use common::*;
use offlinegloss_core::test_util::llm::{Script, ScriptedRule, ScriptedTurn};
use serde_json::json;

const MARKERS: [&str; 6] = [
    "Qzvtext7731",
    "Qzvword7732",
    "Qzvctx7733",
    "Qzvquery7734",
    "Qzvresult7735",
    "Qzvlemma7736",
];

fn marker_script() -> Script {
    let explanation = r#"{"lemma":"Qzvlemma7736","pos":"noun","pronunciation":null,"meaning_in_context":null,"senses":["Qzvresult7735"],"examples":[],"notes":null}"#;
    Script {
        rules: vec![ScriptedRule {
            contains: "Qzvword7732".into(),
            seq2seq: false,
            turn: ScriptedTurn::text(&[explanation]),
        }],
        fallback: Some(ScriptedTurn::text(&["Qzvresult7735 ", "译文"])),
        ..Script::default()
    }
}

fn files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let p = entry.unwrap().path();
        if p.is_dir() {
            files(&p, out);
        } else {
            out.push(p);
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_request_text_in_files_or_log() {
    let e = Env::new(marker_script());
    let s = e.spawn(quick()).await;
    let c = Running::client();
    for stream in [false, true] {
        let r = c
            .post(s.url("/v1/translate"))
            .json(&json!({"text": "Я читаю Qzvtext7731 книгу.", "to": "zh", "stream": stream}))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200);
        assert!(r.text().await.unwrap().contains("Qzvresult7735"));
        let r = c
            .post(s.url("/v1/explain"))
            .json(
                &json!({"word": "Qzvword7732", "context": "a Qzvctx7733 b", "lang": "en",
                          "from": "en", "stream": stream}),
            )
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200);
        assert!(r.text().await.unwrap().contains("Qzvlemma7736"));
    }
    for path in [
        "/v1/dict/lookup?q=Qzvquery7734",
        "/v1/dict/suggest?q=Qzvquery7734",
    ] {
        assert_eq!(c.get(s.url(path)).send().await.unwrap().status(), 200);
    }
    // Errors too: a too-long word and an unknown model.
    let r = c
        .post(s.url("/v1/explain"))
        .json(&json!({"word": "Qzvword7732".repeat(20)}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 400);
    let r = c
        .post(s.url("/v1/translate"))
        .json(&json!({"text": "Qzvtext7731", "to": "zh", "model": "Qzvquery7734"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 404);

    // 008: writing check and wordings, with and without the model.
    let text = "We utilize the Qzvtext7731 for the Qzvquery7734 very soon.";
    for parts in [json!(["rules"]), json!(["rules", "model"])] {
        let r = c
            .post(s.url("/v1/write/check"))
            .json(&json!({"text": text, "parts": parts, "stream": true}))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200);
        assert!(r.text().await.unwrap().contains("event: done"));
    }
    let r = c
        .post(s.url("/v1/write/wordings"))
        .json(&json!({"text": text, "start": 0, "end": 2, "problem": "Qzvctx7733"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);

    // 010: sections with marked headings, and a long check with plan and progress events.
    let mut long = String::new();
    for i in 0..30 {
        long.push_str(&format!("## Qzvquery7734 part {i}\n\n"));
        long.push_str(&"We utilize the Qzvtext7731 tool for the team every week. ".repeat(6));
        long.push_str("\n\n");
    }
    let r = c
        .post(s.url("/v1/write/sections"))
        .json(&json!({"text": long}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let r = c
        .post(s.url("/v1/write/check"))
        .json(
            &json!({"text": long, "parts": ["model"], "only": ["tone"], "intent": "report",
                      "sections": ["Qzvquery7734 part 3", 4], "stream": true}),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let body = r.text().await.unwrap();
    assert!(
        body.contains("event: plan") && body.contains("event: done"),
        "{body}"
    );

    let mut all = Vec::new();
    files(e.data.dir.path(), &mut all);
    assert!(all.iter().any(|p| p.ends_with("user.db")), "{all:?}");
    for f in &all {
        let bytes = std::fs::read(f).unwrap();
        for m in MARKERS {
            assert!(
                !bytes.windows(m.len()).any(|w| w == m.as_bytes()),
                "{m} found in {}",
                f.display()
            );
        }
    }
    let log = e.log_lines();
    assert_eq!(log.len(), 13, "{log:?}");
    for line in &log {
        for m in MARKERS {
            assert!(!line.contains(m), "{line}");
        }
    }
}

/// 009: the phrase finder's queries, sentences and the model's results (SC-007, R8).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_phrase_text_in_files_or_log() {
    let idea = r#"{"results":[{"kind":"phrasing","text":"Qzvresult7735 again","meaning":"Qzvlemma7736","register":"neutral","example":"We did Qzvresult7735 again."}]}"#;
    let replacements = r#"{"results":[{"text":"Qzvresult7735","register":"neutral","sentence":"We discussed the Qzvresult7735 today."}]}"#;
    let script = Script {
        rules: vec![
            ScriptedRule {
                contains: "We discussed the Qzvword7732 today.".into(),
                seq2seq: false,
                turn: ScriptedTurn::text(&[replacements]),
            },
            ScriptedRule {
                contains: "Qzvquery7734".into(),
                seq2seq: false,
                turn: ScriptedTurn::text(&[idea]),
            },
        ],
        ..Script::default()
    };
    let e = Env::with_phrases(script, true);
    let s = e.spawn(quick()).await;
    let c = Running::client();
    let asks = [
        json!({"query": "start Qzvquery7734 over", "parts": ["offline", "model"]}),
        json!({"query": "Qzvword7732", "sentence": "We discussed the Qzvword7732 today.",
               "parts": ["offline", "model"]}),
        json!({"query": "issue", "sentence": "We discussed the issue with Qzvctx7733.",
               "parts": ["offline"]}),
        json!({"query": "Qzvtext7731", "kinds": ["synonym"]}),
    ];
    for stream in [false, true] {
        for ask in &asks {
            let mut ask = ask.clone();
            ask["stream"] = json!(stream);
            let r = c.post(s.url("/v1/phrase")).json(&ask).send().await.unwrap();
            assert_eq!(r.status(), 200);
            let body = r.text().await.unwrap();
            let model = ask["parts"].to_string().contains("model");
            assert!(!model || body.contains("Qzvresult7735"), "{ask} {body}");
        }
    }
    // An error: a sentence without the word.
    let r = c
        .post(s.url("/v1/phrase"))
        .json(&json!({"query": "Qzvword7732", "sentence": "Qzvctx7733 only."}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 400);

    let mut all = Vec::new();
    files(e.data.dir.path(), &mut all);
    assert!(all.iter().any(|p| p.ends_with("user.db")), "{all:?}");
    for f in &all {
        let bytes = std::fs::read(f).unwrap();
        for m in MARKERS {
            assert!(
                !bytes.windows(m.len()).any(|w| w == m.as_bytes()),
                "{m} found in {}",
                f.display()
            );
        }
    }
    let log = e.log_lines();
    assert_eq!(log.len(), 9, "{log:?}");
    for line in &log {
        for m in MARKERS {
            assert!(!line.contains(m), "{line}");
        }
    }
}

/// 011 (FR-021): texts, headings, first words, repairs, breaks and their reasons.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_text_of_the_text_paths_in_files_or_log() {
    let e = Env::without_model(marker_script());
    let s = e.spawn(quick()).await;
    let c = Running::client();
    let long = "The Qzvword7732 opened. The Qzvword7732 is new. The Qzvword7732 has labels. Drivers like \
                Qzvctx7733. The Qzvctx7733 starts early. Many like the Qzvctx7733.";
    let text = format!(
        "Subject: Qzvtext7731\n\nQzvquery7734 begins here and goes on until the end of the Qzvres-\n\
         ult7735 in the next line, as it does in raw text of this kind.\n\n{long}\n"
    );
    let org = format!("* Qzvlemma7736\n\n{long}\n");
    // What must appear in an answer, to be sure that it could have been kept.
    for (path, body, answer) in [
        (
            "text/structure",
            json!({"text": org, "format": "org"}),
            "Qzvlemma7736",
        ),
        ("text/repair", json!({"text": text}), "Qzvresult7735"),
        ("text/breaks", json!({"text": text}), "Qzvctx7733"),
        (
            "write/check",
            json!({"text": text, "only": ["long_paragraph"]}),
            "breaks",
        ),
    ] {
        let r = c
            .post(s.url(&format!("/v1/{path}")))
            .json(&body)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200, "{path}");
        let answered = r.text().await.unwrap();
        assert!(answered.contains(answer), "{path}: {answered}");
    }
    // Errors: a refused change, a format and a paragraph that do not exist.
    for (path, body) in [
        ("repair", json!({"text": text, "refuse": ["Qzvquery7734"]})),
        ("structure", json!({"text": text, "format": "Qzvquery7734"})),
        ("breaks", json!({"text": text, "paragraphs": [99]})),
    ] {
        let r = c
            .post(s.url(&format!("/v1/text/{path}")))
            .json(&body)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 400, "{path}");
    }
    let mut all = Vec::new();
    files(e.data.dir.path(), &mut all);
    assert!(!all.is_empty());
    for f in &all {
        let bytes = std::fs::read(f).unwrap();
        for m in MARKERS {
            assert!(
                !bytes.windows(m.len()).any(|w| w == m.as_bytes()),
                "{m} found in {}",
                f.display()
            );
        }
    }
    let log = e.log_lines();
    assert_eq!(log.len(), 7, "{log:?}");
    for op in [
        "text_structure 200",
        "text_repair 200",
        "text_breaks 200",
        "text_breaks 400",
    ] {
        assert!(log.iter().any(|l| l.contains(op)), "{op}: {log:?}");
    }
    for line in &log {
        for m in MARKERS {
            assert!(!line.contains(m), "{line}");
        }
    }
}
