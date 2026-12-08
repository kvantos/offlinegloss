//! 002 T063/T064: eval set v1 and the runner/report (FR-026, FR-027; research R9).

use offlinegloss_core::cancel::CancelFlag;
use offlinegloss_core::dict::registry;
use offlinegloss_core::lang::Lang;
use offlinegloss_core::llm::eval::{
    self, DIRECTIONS, EvalItem, EvalKind, EvalReport, EvalSet, render_markdown,
};
use offlinegloss_core::test_util::TestData;
use offlinegloss_core::test_util::llm::{Script, ScriptedEngine, ScriptedTurn, eval_script};

#[test]
fn set_v1_shape() {
    let set = EvalSet::v1();
    assert_eq!(set.version, 1);
    assert_eq!(set.sentences.len(), 90);
    for l in Lang::ALL {
        assert_eq!(
            set.sentences.iter().filter(|s| s.lang == l).count(),
            30,
            "{l}"
        );
        assert_eq!(set.words.iter().filter(|w| w.lang == l).count(), 10, "{l}");
        let multi = set
            .sentences
            .iter()
            .filter(|s| s.lang == l && s.text.contains("\n\n"))
            .count();
        assert_eq!(multi, 2, "{l}: multi-paragraph");
    }
    assert_eq!(
        set.sentences
            .iter()
            .filter(|s| s.text.contains("\n\n"))
            .count(),
        6
    );
    assert!(
        set.words
            .iter()
            .all(|w| !w.context.is_empty() && w.explain_lang != w.lang)
    );
    assert!(set.words.iter().any(|w| w.word == "книгами"));
    let mut ids: Vec<_> = set
        .sentences
        .iter()
        .map(|s| &s.id)
        .chain(set.words.iter().map(|w| &w.id))
        .collect();
    let n = ids.len();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), n, "unique ids");
    // Every sentence is written in its own language.
    for s in &set.sentences {
        assert!(
            offlinegloss_core::lang::in_target_lang(&s.text, s.lang),
            "{}",
            s.id
        );
    }
}

#[test]
fn items_order_and_limit() {
    let set = EvalSet::v1();
    let all = set.items(None, None);
    assert_eq!(all.len(), 180 + 30);
    for (from, to) in DIRECTIONS {
        let n = all
            .iter()
            .filter(|i| matches!(i, EvalItem::Translate { from: f, to: t, .. } if *f == from && *t == to))
            .count();
        assert_eq!(n, 30, "{from}>{to}");
    }
    assert_eq!(all[0].id(), "s-zh-01>en");
    assert_eq!(all[30].id(), "s-zh-01>ru");
    assert_eq!(all[180].id(), "w-zh-01");
    assert_eq!(set.items(None, None), all, "stable");

    let few = set.items(None, Some(2));
    assert_eq!(few.len(), 12 + 6);
    assert_eq!(
        few.iter().map(EvalItem::id).collect::<Vec<_>>()[..4],
        ["s-zh-01>en", "s-zh-02>en", "s-zh-01>ru", "s-zh-02>ru"]
    );
    assert_eq!(set.items(Some(EvalKind::Translate), Some(1)).len(), 6);
    assert_eq!(set.items(Some(EvalKind::Explain), None).len(), 30);
}

fn run(script: Script, limit: usize, stop: &CancelFlag) -> (EvalReport, String) {
    run_stopping(script, limit, stop, None)
}

/// `stop_after`: sets `stop` that long after the runner starts.
fn run_stopping(
    script: Script,
    limit: usize,
    stop: &CancelFlag,
    stop_after: Option<std::time::Duration>,
) -> (EvalReport, String) {
    let t = TestData::with_fixtures();
    let dicts = registry::open_enabled(&t.db(), &t.paths, &[]).unwrap();
    let engine = ScriptedEngine::with_info(script, "tiny", 4096);
    let header = eval::header(
        offlinegloss_core::llm::LlmEngine::model_info(&engine),
        "Tiny",
        "1",
        Some("ab".repeat(32)),
        Some(limit),
        None,
    );
    let items = EvalSet::v1().items(None, Some(limit));
    let mut jsonl = Vec::new();
    let mut seen = 0;
    if let Some(d) = stop_after {
        let s = stop.clone();
        std::thread::spawn(move || {
            std::thread::sleep(d);
            s.cancel();
        });
    }
    let report = eval::run(
        &engine,
        header,
        &items,
        &dicts,
        stop,
        &mut jsonl,
        &mut |done, planned, _| {
            seen = done;
            assert_eq!(planned, items.len());
        },
    )
    .unwrap();
    assert_eq!(seen, report.items.len());
    (report, String::from_utf8(jsonl).unwrap())
}

/// Timings and the date vary between runs.
fn redacted(mut r: EvalReport) -> String {
    r.header.date = "DATE".into();
    r.header.threads = 4;
    for i in &mut r.items {
        i.ttft_ms = 0;
        i.total_ms = 0;
        i.tokens_per_s = None;
    }
    render_markdown(&r)
}

#[test]
fn report_with_checks_and_summary() {
    let (r, jsonl) = run(eval_script(), 2, &CancelFlag::new());
    assert_eq!(r.items.len(), 18);
    assert!(!r.incomplete);
    let lines: Vec<serde_json::Value> = jsonl
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 18);
    assert_eq!(lines[0]["id"], "s-zh-01>en");
    assert_eq!(lines[0]["output"], "I am reading.");
    assert_eq!(lines[0]["in_target_lang"], true);
    assert_eq!(lines[0]["rating"], serde_json::Value::Null);
    assert!(lines[0]["tokens"].as_u64().unwrap() >= 1);
    let kn = lines.iter().find(|l| l["input"] == "книгами").unwrap();
    assert_eq!(kn["structured"], true);
    assert_eq!(
        kn["matches_dictionary"], true,
        "fixture gloss 'book' is among the senses"
    );
    assert_eq!(kn["explanation"]["lemma"], "книга");
    assert_eq!(kn["context"], "Он пришёл домой с книгами.");
    // A word missing from the fixture dictionaries has no dictionary check.
    let ran = lines.iter().find(|l| l["input"] == "ran").unwrap();
    assert_eq!(ran["matches_dictionary"], serde_json::Value::Null);

    let md = redacted(r.clone());
    for s in [
        "| Eval set | v1 |",
        "| Prompt version | 1 |",
        "| Context | 4096 |",
        "| Rating |",
        "partial: first 2",
    ] {
        assert!(md.contains(s), "{s}");
    }
    insta::assert_snapshot!(md);

    // Two runs list the same items in the same order.
    let (again, _) = run(eval_script(), 2, &CancelFlag::new());
    assert_eq!(redacted(again), md);
}

#[test]
fn wrong_language_and_broken_answers_are_flagged() {
    let script = Script {
        fallback: Some(ScriptedTurn::text(&["Hello there"])),
        ..Script::default()
    };
    let (r, _) = run(script, 1, &CancelFlag::new());
    let zh_en = &r.items[0];
    assert_eq!(zh_en.in_target_lang, Some(true));
    let zh_ru = &r.items[1];
    assert_eq!(zh_ru.in_target_lang, Some(false));
    let word = r
        .items
        .iter()
        .find(|i| i.kind == EvalKind::Explain)
        .unwrap();
    assert_eq!(word.structured, Some(false));
    let md = render_markdown(&r);
    assert!(md.contains("| zh → ru | 1 | 0/1 (0%) |"), "{md}");
    assert!(md.contains("**no**"));
}

#[test]
fn stop_finishes_the_current_item_and_marks_incomplete() {
    let stop = CancelFlag::new();
    // Each item takes 3 × 150 ms; stop arrives during the first one.
    let script = Script {
        fallback: Some(ScriptedTurn::slow(&["I ", "am ", "reading."], 150)),
        ..Script::default()
    };
    let (r, jsonl) = run_stopping(
        script,
        2,
        &stop,
        Some(std::time::Duration::from_millis(200)),
    );
    assert!(r.incomplete);
    assert_eq!(r.items.len(), 1, "the item in progress finished");
    assert_eq!(r.items[0].output, "I am reading.");
    assert_eq!(jsonl.lines().count(), 1);
    assert!(render_markdown(&r).contains("**incomplete**: stopped after 1 of 18 items"));
}
