//! T056: favorites store (data-model.md §2 `favorites`, spec US4 scenario 3).

use offlinegloss_core::CoreError;
use offlinegloss_core::dict::registry;
use offlinegloss_core::test_util::TestData;
use offlinegloss_core::userdata::{favorites, history};

#[test]
fn add_remove_list_and_uniqueness() {
    let t = TestData::new();
    let db = t.db();
    assert!(favorites::add(&db, "книга", "ru", None).unwrap());
    assert!(
        !favorites::add(&db, "книга", "ru", None).unwrap(),
        "duplicate ignored"
    );
    assert!(favorites::add(&db, "книга", "ru", Some(("test-ru-en", "книга"))).unwrap());
    assert!(!favorites::add(&db, "книга", "ru", Some(("test-ru-en", "книга"))).unwrap());
    assert!(favorites::add(&db, "книга", "und", None).unwrap());
    assert_eq!(favorites::list(&db).unwrap().len(), 3);

    favorites::remove(&db, "книга", "ru", Some(("test-ru-en", "книга"))).unwrap();
    let left = favorites::list(&db).unwrap();
    assert_eq!(left.len(), 2);
    assert!(left.iter().all(|f| f.dict_id.is_none()));
    assert!(matches!(
        favorites::remove(&db, "книга", "ru", Some(("test-ru-en", "книга"))),
        Err(CoreError::NotFound(_))
    ));
}

#[test]
fn favorites_survive_history_clear() {
    let t = TestData::new();
    let db = t.db();
    history::record(&db, "книга", "ru").unwrap();
    favorites::add(&db, "книга", "ru", None).unwrap();
    history::clear(&db).unwrap();
    assert!(history::list(&db, None, 50).unwrap().is_empty());
    assert_eq!(favorites::list(&db).unwrap()[0].query, "книга");
}

#[test]
fn removed_dictionary_is_flagged() {
    let t = TestData::with_fixtures();
    let db = t.db();
    favorites::add(&db, "книга", "ru", Some(("test-ru-en", "книга"))).unwrap();
    favorites::add(&db, "book", "en", None).unwrap();
    let installed = |db| {
        favorites::list(db)
            .unwrap()
            .into_iter()
            .map(|f| (f.query, f.dict_installed))
            .collect::<Vec<_>>()
    };
    let mut v = installed(&db);
    v.sort();
    assert_eq!(v, [("book".into(), true), ("книга".into(), true)]);
    registry::remove(&db, &t.paths, "test-ru-en").unwrap();
    let mut v = installed(&db);
    v.sort();
    assert_eq!(v, [("book".into(), true), ("книга".into(), false)]);
}
