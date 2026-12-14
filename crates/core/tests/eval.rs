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

// ------------------------------------------------------------------ 007 US3 (T054, T055)

mod summaries_007 {
    use super::*;
    use offlinegloss_core::llm::eval::{EvalSummary, compare, render_comparison_table, summary};
    use offlinegloss_core::llm::{ModelKind, PromptFormat};

    fn translation_run(limit: Option<usize>) -> EvalReport {
        let t = TestData::with_fixtures();
        let dicts = registry::open_enabled(&t.db(), &t.paths, &[]).unwrap();
        let script = Script {
            fallback: Some(ScriptedTurn::text(&["Я читаю."])),
            ..Script::default()
        };
        let engine = ScriptedEngine::with_info(script, "transl", 1024)
            .with_prompt_format(PromptFormat::LangTag);
        let info = offlinegloss_core::llm::LlmEngine::model_info(&engine);
        let header = eval::header(info, "MADLAD", "1", None, limit, None);
        assert_eq!(header.kind, ModelKind::Translation);
        let items = EvalSet::v1().items_for(header.kind, None, limit);
        eval::run(
            &engine,
            header,
            &items,
            &dicts,
            &CancelFlag::new(),
            &mut Vec::new(),
            &mut |_, _, _| {},
        )
        .unwrap()
    }

    #[test]
    fn translation_only_model_runs_translations_only() {
        assert_eq!(
            EvalSet::v1()
                .items_for(ModelKind::Translation, None, None)
                .len(),
            180
        );
        assert_eq!(
            EvalSet::v1()
                .items_for(ModelKind::Translation, Some(EvalKind::Explain), None)
                .len(),
            180
        );
        let r = translation_run(Some(2));
        assert_eq!(r.items.len(), 12);
        assert!(r.items.iter().all(|i| i.kind == EvalKind::Translate));
        let md = render_markdown(&r);
        assert!(md.contains("| Kind | translation-only |"), "{md}");
        assert!(!md.contains("## Words"));
        assert!(md.contains("Words: not supported by this model (translation-only)."));
        let s = summary(&r);
        assert!(s.words.is_empty());
        assert!(!s.explanations_supported);
        assert_eq!(s.directions.len(), 6);
        assert!(s.partial && s.complete);
        // ru>en: "Я читаю." is not English.
        let ru_en = s
            .directions
            .iter()
            .find(|d| d.direction == "ru>en")
            .unwrap();
        assert_eq!((ru_en.items, ru_en.in_target), (2, 0));
        let zh_ru = s
            .directions
            .iter()
            .find(|d| d.direction == "zh>ru")
            .unwrap();
        assert_eq!(zh_ru.in_target, 2);
    }

    #[test]
    fn general_summary_matches_the_report() {
        let (r, _) = run(eval_script(), 2, &CancelFlag::new());
        let s = summary(&r);
        assert_eq!(s.format, 1);
        assert!(s.explanations_supported);
        assert_eq!(s.header.kind, ModelKind::General);
        assert_eq!(s.directions.len(), 6);
        assert_eq!(s.words.len(), 3);
        let md = render_markdown(&r);
        assert!(md.contains("| Kind | general |"));
        for d in &s.directions {
            let ttft = d.median_ttft_ms.unwrap();
            let row = format!("| {} | {} |", d.direction.replace('>', " → "), d.items);
            let line = md.lines().find(|l| l.starts_with(&row)).unwrap();
            assert!(line.contains(&format!("| {ttft} |")), "{line} vs {ttft}");
        }
        let ru = s.words.iter().find(|w| w.lang == Lang::Ru).unwrap();
        assert_eq!((ru.items, ru.structured), (2, 2));
        assert!(ru.checked <= ru.items && ru.matches <= ru.checked);
        // Round trip through JSON, as eval compare reads it.
        let back: EvalSummary = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back, s);
    }

    fn fixed(mut s: EvalSummary, id: &str) -> EvalSummary {
        s.header.model_id = id.into();
        s.header.date = "DATE".into();
        for d in &mut s.directions {
            d.median_ttft_ms = Some(1400);
            d.median_tokens_per_s = Some(11.1);
        }
        for w in &mut s.words {
            w.median_total_ms = Some(25_600);
        }
        s
    }

    #[test]
    fn comparison_of_three_models() {
        let (g, _) = run(eval_script(), 2, &CancelFlag::new());
        let general = fixed(summary(&g), "gen-a");
        let mut only_tr = general.clone();
        only_tr.header.model_id = "gen-b".into();
        only_tr.words.clear();
        only_tr.header.only = Some(EvalKind::Translate);
        let madlad = fixed(summary(&translation_run(Some(2))), "madlad");
        let c = compare(vec![general.clone(), only_tr, madlad]).unwrap();
        assert_eq!(c.set_version, 1);
        assert_eq!(c.rows.len(), 6 + 3);
        let words_zh = c
            .rows
            .iter()
            .find(|r| r.kind == "words" && r.key == "zh")
            .unwrap();
        assert_eq!(words_zh.cells[1], "–");
        assert_eq!(words_zh.cells[2], "not supported");
        insta::assert_snapshot!(render_comparison_table(&c));

        let mut v2 = general;
        v2.header.eval_set = 2;
        let err = compare(vec![v2, fixed(summary(&g), "x")]).unwrap_err();
        assert_eq!(err, "reports use different eval sets: v1, v2");
    }
}
