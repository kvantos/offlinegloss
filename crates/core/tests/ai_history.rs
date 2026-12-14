//! 002 T070: AI history (data-model.md §2 AiHistory.*; FR-025).

use offlinegloss_core::test_util::TestData;
use offlinegloss_core::userdata::ai_history::{self, AiKind, HistoryEntry, HistoryKind, NewAiItem};
use offlinegloss_core::userdata::history;

fn item<'a>(kind: AiKind, input: &'a str, result: &'a str) -> NewAiItem<'a> {
    NewAiItem {
        kind,
        input,
        context: (kind == AiKind::Explain).then_some("Он пришёл с книгами."),
        source_lang: "ru",
        target_lang: "en",
        result,
        model_id: "tiny",
        prompt_version: 1,
        server: None,
    }
}

fn pause() {
    // Times have millisecond precision; keep the order unambiguous.
    std::thread::sleep(std::time::Duration::from_millis(3));
}

#[test]
fn record_get_and_list() {
    let t = TestData::new();
    let db = t.db();
    let a = ai_history::record(&db, &item(AiKind::Translate, "Привет", "Hello")).unwrap();
    pause();
    let b = ai_history::record(
        &db,
        &item(AiKind::Explain, "книгами", r#"{"word":"книгами"}"#),
    )
    .unwrap();
    let got = ai_history::get(&db, b).unwrap().unwrap();
    assert_eq!(got.kind, AiKind::Explain);
    assert_eq!(got.input, "книгами");
    assert_eq!(got.context.as_deref(), Some("Он пришёл с книгами."));
    assert_eq!(
        (got.source_lang.as_str(), got.target_lang.as_str()),
        ("ru", "en")
    );
    assert_eq!(got.model_id, "tiny");
    assert_eq!(got.prompt_version, 1);
    assert!(!got.favorite);
    assert!(
        got.created_at.ends_with('Z') && got.created_at.len() == 24,
        "{}",
        got.created_at
    );
    assert_eq!(ai_history::get(&db, 999).unwrap(), None);

    let all: Vec<i64> = ai_history::list(&db, None, None, 10)
        .unwrap()
        .iter()
        .map(|i| i.id)
        .collect();
    assert_eq!(all, [b, a], "newest first");
    let tr = ai_history::list(&db, Some(AiKind::Translate), None, 10).unwrap();
    assert_eq!(tr.len(), 1);
    assert_eq!(
        ai_history::list(&db, None, Some("HELLO"), 10).unwrap()[0].id,
        a
    );
    assert_eq!(ai_history::list(&db, None, None, 1).unwrap().len(), 1);
    assert!(ai_history::record(&db, &item(AiKind::Translate, " ", "x")).is_err());
}

#[test]
fn merged_with_lookups_by_time() {
    let t = TestData::new();
    let db = t.db();
    history::record(&db, "книга", "ru").unwrap();
    pause();
    let a = ai_history::record(&db, &item(AiKind::Translate, "Привет", "Hello")).unwrap();
    pause();
    history::record(&db, "book", "en").unwrap();
    let rows = ai_history::merged(&db, HistoryKind::All, None, 10).unwrap();
    let labels: Vec<String> = rows
        .iter()
        .map(|r| match r {
            HistoryEntry::Lookup(h) => h.query.clone(),
            HistoryEntry::Ai(i) => format!("#{}", i.id),
        })
        .collect();
    assert_eq!(
        labels,
        ["book".to_owned(), format!("#{a}"), "книга".to_owned()]
    );
    assert_eq!(
        ai_history::merged(&db, HistoryKind::Lookup, None, 10)
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        ai_history::merged(&db, HistoryKind::Ai(AiKind::Translate), None, 10)
            .unwrap()
            .len(),
        1
    );
    assert!(
        ai_history::merged(&db, HistoryKind::Ai(AiKind::Explain), None, 10)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        ai_history::merged(&db, HistoryKind::All, None, 2)
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn delete_clear_and_favorites() {
    let t = TestData::new();
    let db = t.db();
    let a = ai_history::record(&db, &item(AiKind::Translate, "Привет", "Hello")).unwrap();
    let b = ai_history::record(&db, &item(AiKind::Translate, "Пока", "Bye")).unwrap();
    let c = ai_history::record(&db, &item(AiKind::Translate, "Да", "Yes")).unwrap();

    ai_history::set_favorite(&db, b, true).unwrap();
    assert!(ai_history::get(&db, b).unwrap().unwrap().favorite);
    assert_eq!(
        ai_history::favorites(&db)
            .unwrap()
            .iter()
            .map(|i| i.id)
            .collect::<Vec<_>>(),
        [b]
    );
    ai_history::set_favorite(&db, b, false).unwrap();
    assert!(ai_history::favorites(&db).unwrap().is_empty());
    ai_history::set_favorite(&db, b, true).unwrap();
    assert_eq!(
        ai_history::set_favorite(&db, 999, true).unwrap_err().code(),
        "not_found"
    );

    ai_history::delete(&db, a).unwrap();
    assert_eq!(ai_history::delete(&db, a).unwrap_err().code(), "not_found");

    history::record(&db, "книга", "ru").unwrap();
    // Clearing keeps favorites, as for lookups in 001.
    assert_eq!(ai_history::clear(&db).unwrap(), 1);
    assert!(ai_history::get(&db, c).unwrap().is_none());
    assert!(ai_history::get(&db, b).unwrap().is_some());
}
