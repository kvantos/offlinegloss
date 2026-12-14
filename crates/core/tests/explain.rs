//! 002 T046: parsing and validation of recorded model answers (FR-019, FR-020, research R8).
//! Fixtures are real spike outputs (`target/spike/results.jsonl`).

use offlinegloss_core::dict::{Entry, EntryBody, EntryHit, MatchKind};
use offlinegloss_core::lang::Lang;
use offlinegloss_core::llm::explain::{
    Invalid, apply_dictionary_lemma, dictionary_hits, parse, unstructured_text, word_lang,
};

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!(
        "{}/tests/fixtures/explain/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

fn hit(headword: &str, matched: MatchKind) -> EntryHit {
    EntryHit {
        dict_id: "ru-en".into(),
        dict_name: "Russian–English".into(),
        matched,
        entry: Entry {
            headword: headword.into(),
            variants: vec![],
            pron: None,
            pos: Some("noun".into()),
            body: EntryBody::Text {
                content: "book".into(),
            },
        },
    }
}

#[test]
fn valid_gemma_answers_are_structured() {
    for name in [
        "gemma4-e2b-knigami.json",
        "gemma4-e2b-dasuan.json",
        "gemma4-e2b-reluctant.json",
    ] {
        let s = parse(&fixture(name)).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        assert!(!s.senses.is_empty() && !s.examples.is_empty(), "{name}");
    }
    let s = parse(&fixture("gemma4-e2b-dasuan.json")).unwrap();
    assert_eq!(s.lemma, "打算");
    assert_eq!(s.pos, "verb");
    assert_eq!(s.pronunciation.as_deref(), Some("dǎsuàn"));
    assert_eq!(s.senses, ["to plan", "to intend"]);
    assert_eq!(s.examples[0].source, "我打算明年去北京。");
    assert_eq!(
        s.examples[0].translation,
        "I plan to go to Beijing next year."
    );
}

#[test]
fn json_fragments_as_senses_are_invalid() {
    assert_eq!(
        parse(&fixture("qwen35-4b-dasuan-fragments.json")),
        Err(Invalid::NoSense)
    );
    assert_eq!(
        parse(&fixture("qwen35-0.8b-knigami-comma-senses.json")),
        Err(Invalid::NoSense)
    );
    assert_eq!(
        parse(&fixture("qwen35-0.8b-dasuan-brace-senses.json")),
        Err(Invalid::NoSense)
    );
}

#[test]
fn dictionary_lemma_overrides_an_inflected_one() {
    let mut s = parse(&fixture("qwen35-2b-knigami-inflected.json")).unwrap();
    assert_eq!(s.lemma, "книгами");
    let hits = vec![hit(
        "книга",
        MatchKind::Form {
            form: "книгами".into(),
            tags: Some("instrumental plural".into()),
        },
    )];
    apply_dictionary_lemma(&mut s, &hits);
    assert_eq!(s.lemma, "книга");

    // A prefix match is about another word: no override, and not a dictionary hit.
    let mut s = parse(&fixture("qwen35-2b-knigami-inflected.json")).unwrap();
    let prefix = vec![hit("книгарня", MatchKind::Prefix)];
    apply_dictionary_lemma(&mut s, &dictionary_hits(&prefix));
    assert_eq!(s.lemma, "книгами");
    assert!(dictionary_hits(&prefix).is_empty());
}

#[test]
fn empty_optional_strings_become_none() {
    let s = parse(
        r#"{"lemma": "книга", "pos": "noun", "pronunciation": "", "meaning_in_context": "  ",
            "senses": ["book"], "examples": [{"source": "", "translation": "x"}], "notes": ""}"#,
    )
    .unwrap();
    assert_eq!(s.pronunciation, None);
    assert_eq!(s.meaning_in_context, None);
    assert_eq!(s.notes, None);
    assert!(
        s.examples.is_empty(),
        "an example without source is dropped"
    );
}

#[test]
fn missing_required_fields_are_invalid() {
    let base = r#""pronunciation": "", "meaning_in_context": "", "examples": [], "notes": """#;
    assert_eq!(
        parse(&format!(r#"{{"pos": "noun", "senses": ["book"], {base}}}"#)),
        Err(Invalid::Missing("lemma"))
    );
    assert_eq!(
        parse(&format!(
            r#"{{"lemma": "книга", "pos": " ", "senses": ["book"], {base}}}"#
        )),
        Err(Invalid::Missing("pos"))
    );
    assert_eq!(
        parse(&format!(r#"{{"lemma": "книга", "pos": "noun", {base}}}"#)),
        Err(Invalid::Missing("senses"))
    );
    assert_eq!(
        parse(&format!(
            r#"{{"lemma": "книга", "pos": "noun", "senses": [], {base}}}"#
        )),
        Err(Invalid::NoSense)
    );
}

#[test]
fn truncated_and_prose_answers_are_invalid() {
    assert_eq!(parse(&fixture("truncated.txt")), Err(Invalid::NotJson));
    assert_eq!(parse(&fixture("prose.txt")), Err(Invalid::NotJson));
}

#[test]
fn fenced_json_with_think_block_is_accepted() {
    let raw = format!(
        "<think>\nhmm\n</think>\n```json\n{}\n```",
        fixture("gemma4-e2b-reluctant.json").trim()
    );
    assert_eq!(parse(&raw).unwrap().lemma, "reluctant");
}

#[test]
fn unstructured_text_is_readable() {
    let t = unstructured_text(&fixture("qwen35-0.8b-knigami-comma-senses.json"));
    assert!(t.starts_with("книгами\nn. (intransitive)"), "{t}");
    assert!(!t.contains("\", \""), "fragments are left out: {t}");
    assert!(t.contains("Russian — He came home with books."), "{t}");
    let p = unstructured_text(&fixture("prose.txt"));
    assert!(p.starts_with("The word \"reluctant\" is an adjective."));
    assert!(p.ends_with("leave the party."));
    assert!(unstructured_text("").contains("no answer"));
}

#[test]
fn word_language() {
    assert_eq!(word_lang("книгами", None, &[]).unwrap(), Lang::Ru);
    assert_eq!(word_lang("打算", None, &[]).unwrap(), Lang::Zh);
    assert_eq!(
        word_lang("dasuan", None, &[hit("打算", MatchKind::Pinyin)]).unwrap(),
        Lang::Zh
    );
    assert_eq!(word_lang("book", Some(Lang::En), &[]).unwrap(), Lang::En);
    assert!(word_lang("123", None, &[]).is_err());
}

// ------------------------------------------------------------------ service (T051)

mod service {
    use super::*;
    use offlinegloss_core::cancel::CancelFlag;
    use offlinegloss_core::llm::LlmError;
    use offlinegloss_core::llm::explain::{ExplainRequest, ExplanationBody};
    use offlinegloss_core::llm::service::explain;
    use offlinegloss_core::test_util::llm::{Script, ScriptedEngine, ScriptedTurn};

    fn req(word: &str, context: Option<&str>) -> ExplainRequest {
        ExplainRequest {
            word: word.into(),
            context: context.map(Into::into),
            lang: Lang::En,
            from: None,
        }
    }

    fn knigami_hits() -> Vec<EntryHit> {
        vec![hit(
            "книга",
            MatchKind::Form {
                form: "книгами".into(),
                tags: Some("instrumental plural".into()),
            },
        )]
    }

    fn engine(answers: &[String]) -> ScriptedEngine {
        ScriptedEngine::new(Script::turns(
            answers.iter().map(|a| ScriptedTurn::text(&[a])).collect(),
        ))
    }

    #[test]
    fn structured_with_dictionary_reference() {
        let e = engine(&[fixture("qwen35-2b-knigami-inflected.json")]);
        let x = explain(
            &e,
            &req("книгами", Some("Он пришёл с книгами.")),
            &knigami_hits(),
            &CancelFlag::new(),
        )
        .unwrap();
        let ExplanationBody::Structured(s) = &x.body else {
            panic!("{:?}", x.body)
        };
        assert_eq!(s.lemma, "книга", "dictionary headword wins");
        assert!(x.backed_by_dictionary);
        assert_eq!(x.from, Lang::Ru);
        assert_eq!(x.model_id, "scripted");
        let reqs = e.requests();
        assert_eq!(reqs.len(), 1, "no retry");
        let r = &reqs[0];
        assert!(r.grammar.is_some() && r.json_schema.is_some());
        assert_eq!(r.max_tokens, 400);
        assert!((r.temperature - 0.2).abs() < 1e-6);
        let user = &r.messages().last().unwrap().content;
        assert!(user.contains("Word: книгами"));
        assert!(user.contains("Sentence: Он пришёл с книгами."));
        assert!(user.contains("Base form (from the dictionary): книга"));
        assert!(
            user.contains("Dictionary entries:\nкнига  noun\n  book"),
            "{user}"
        );
    }

    #[test]
    fn invalid_then_valid_retries_greedily() {
        let e = engine(&[
            fixture("qwen35-4b-dasuan-fragments.json"),
            fixture("gemma4-e2b-dasuan.json"),
        ]);
        let x = explain(&e, &req("打算", None), &[], &CancelFlag::new()).unwrap();
        let ExplanationBody::Structured(s) = &x.body else {
            panic!("{:?}", x.body)
        };
        assert_eq!(s.meaning_in_context, None, "no context given → dropped");
        assert!(!x.backed_by_dictionary);
        let reqs = e.requests();
        assert_eq!(reqs.len(), 2);
        assert_eq!(reqs[1].temperature, 0.0);
        assert!(
            reqs[0]
                .messages()
                .last()
                .unwrap()
                .content
                .contains("Dictionary entries: none")
        );
    }

    #[test]
    fn invalid_twice_falls_back_to_unstructured() {
        let e = engine(&[fixture("truncated.txt"), fixture("prose.txt")]);
        let x = explain(&e, &req("reluctant", None), &[], &CancelFlag::new()).unwrap();
        let ExplanationBody::Unstructured { text } = &x.body else {
            panic!("{:?}", x.body)
        };
        assert!(text.starts_with("The word \"reluctant\""), "{text}");
        assert_eq!(e.requests().len(), 2);
    }

    #[test]
    fn cancellation_is_an_error() {
        let e = ScriptedEngine::new(Script::turns(vec![ScriptedTurn::slow(&["{", "}"], 2000)]));
        let cancel = CancelFlag::new();
        let c = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(50));
            c.cancel();
        });
        let t = std::time::Instant::now();
        let r = explain(&e, &req("книгами", None), &[], &cancel);
        assert!(matches!(r, Err(LlmError::Cancelled)), "{r:?}");
        assert!(t.elapsed() < std::time::Duration::from_secs(1));
    }

    #[test]
    fn bad_input_is_rejected_before_generation() {
        let e = engine(&[]);
        assert!(explain(&e, &req("  ", None), &[], &CancelFlag::new()).is_err());
        assert!(explain(&e, &req("123", None), &[], &CancelFlag::new()).is_err());
        assert!(e.requests().is_empty());
    }
}
