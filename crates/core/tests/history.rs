//! T055: history store (data-model.md §2 `history`, spec US4 scenarios 1, 2).

use offlinegloss_core::CoreError;
use offlinegloss_core::test_util::TestData;
use offlinegloss_core::userdata::db::UserDb;
use offlinegloss_core::userdata::history;

fn queries(db: &UserDb) -> Vec<(String, i64)> {
    history::list(db, None, 50)
        .unwrap()
        .into_iter()
        .map(|h| (h.query, h.count))
        .collect()
}

#[test]
fn record_dedups_and_orders_newest_first() {
    let t = TestData::new();
    let db = t.db();
    history::record(&db, "книга", "ru").unwrap();
    history::record(&db, "图书馆", "zh").unwrap();
    let first = history::get(&db, "книга", "ru").unwrap().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(5));
    // Different spelling of the same normalized query: deduplicated.
    history::record(&db, "Кни́га", "ru").unwrap();
    assert_eq!(queries(&db), [("Кни́га".into(), 2), ("图书馆".into(), 1)]);
    let again = history::get(&db, "книга", "ru").unwrap().unwrap();
    assert_eq!(again.first_at, first.first_at);
    assert!(
        again.last_at > first.last_at,
        "{} > {}",
        again.last_at,
        first.last_at
    );
}

#[test]
fn same_text_in_another_language_is_separate() {
    let t = TestData::new();
    let db = t.db();
    history::record(&db, "tan", "en").unwrap();
    history::record(&db, "tan", "und").unwrap();
    assert_eq!(history::list(&db, None, 50).unwrap().len(), 2);
}

#[test]
fn search_limit_delete_clear() {
    let t = TestData::new();
    let db = t.db();
    for (q, l) in [
        ("книга", "ru"),
        ("книжка", "ru"),
        ("book", "en"),
        ("Bookshelf", "en"),
    ] {
        history::record(&db, q, l).unwrap();
    }
    let found = |s: &str| -> Vec<String> {
        history::list(&db, Some(s), 50)
            .unwrap()
            .into_iter()
            .map(|h| h.query)
            .collect()
    };
    let mut kn = found("кни");
    kn.sort();
    assert_eq!(kn, ["книга", "книжка"]);
    assert_eq!(found("BOOK").len(), 2);
    assert!(
        found("ru").is_empty(),
        "language code is not part of the search"
    );
    assert_eq!(history::list(&db, None, 2).unwrap().len(), 2);

    assert_eq!(history::delete(&db, "книга", Some("ru")).unwrap(), 1);
    assert!(matches!(
        history::delete(&db, "книга", None),
        Err(CoreError::NotFound(_))
    ));
    assert_eq!(history::delete(&db, "BOOK", None).unwrap(), 1);
    assert_eq!(history::clear(&db).unwrap(), 2);
    assert!(queries(&db).is_empty());
}

#[test]
fn concurrent_records_are_all_counted() {
    let t = TestData::new();
    let path = t.paths.user_db();
    let handles: Vec<_> = (0..2)
        .map(|_| {
            let path = path.clone();
            std::thread::spawn(move || {
                let db = UserDb::open(&path).unwrap();
                history::record(&db, "книга", "ru").unwrap();
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
    assert_eq!(
        history::get(&t.db(), "книга", "ru").unwrap().unwrap().count,
        2
    );
}

#[test]
fn empty_query_is_rejected() {
    let t = TestData::new();
    assert!(matches!(
        history::record(&t.db(), "  ", "en"),
        Err(CoreError::InvalidInput(_))
    ));
}
