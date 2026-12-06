//! T034: registry management (spec US2 scenario 4, FR-010, FR-012).

use offlinegloss_core::CoreError;
use offlinegloss_core::dict::LookupQuery;
use offlinegloss_core::dict::lookup::lookup;
use offlinegloss_core::dict::registry::{self, open_enabled};
use offlinegloss_core::test_util::TestData;

fn order(t: &TestData) -> Vec<(String, i64)> {
    registry::list(&t.db(), &t.paths)
        .unwrap()
        .dictionaries
        .into_iter()
        .map(|d| (d.id, d.position))
        .collect()
}

fn hits(t: &TestData, q: &str) -> usize {
    let d = open_enabled(&t.db(), &t.paths, &[]).unwrap();
    lookup(&d, &LookupQuery::new(q)).unwrap().hits.len()
}

#[test]
fn disable_and_enable_change_lookup() {
    let t = TestData::with_fixtures();
    let db = t.db();
    assert_eq!(hits(&t, "图书馆"), 1);
    registry::set_enabled(&db, "test-zh-en", false).unwrap();
    assert_eq!(hits(&t, "图书馆"), 0);
    registry::set_enabled(&db, "test-zh-en", true).unwrap();
    assert_eq!(hits(&t, "图书馆"), 1);
    assert!(matches!(
        registry::set_enabled(&db, "nope", true),
        Err(CoreError::NotFound(_))
    ));
}

#[test]
fn move_renumbers_without_gaps() {
    let t = TestData::with_fixtures();
    let db = t.db();
    let ids = |t: &TestData| order(t).into_iter().map(|(i, _)| i).collect::<Vec<_>>();
    assert_eq!(ids(&t), ["test-zh-en", "test-ru-en", "test-en"]);
    registry::move_to(&db, "test-en", 0).unwrap();
    assert_eq!(ids(&t), ["test-en", "test-zh-en", "test-ru-en"]);
    registry::move_to(&db, "test-en", 99).unwrap();
    assert_eq!(ids(&t), ["test-zh-en", "test-ru-en", "test-en"]);
    registry::move_to(&db, "test-ru-en", 0).unwrap();
    assert_eq!(
        order(&t),
        [
            ("test-ru-en".into(), 0),
            ("test-zh-en".into(), 1),
            ("test-en".into(), 2)
        ]
    );
}

#[test]
fn moved_order_changes_result_grouping() {
    let t = TestData::with_fixtures();
    registry::move_to(&t.db(), "test-en", 0).unwrap();
    let d = open_enabled(&t.db(), &t.paths, &[]).unwrap();
    let r = lookup(&d, &LookupQuery::new("tan")).unwrap();
    assert_eq!(r.hits[0].dict_id, "test-en");
}

#[test]
fn remove_deletes_file_and_row() {
    let t = TestData::with_fixtures();
    let db = t.db();
    let file = t.paths.dictionaries_dir().join("test-ru-en.ogdict");
    assert!(file.exists());
    registry::remove(&db, &t.paths, "test-ru-en").unwrap();
    assert!(!file.exists());
    assert_eq!(order(&t), [("test-zh-en".into(), 0), ("test-en".into(), 1)]);
    assert!(matches!(
        registry::remove(&db, &t.paths, "test-ru-en"),
        Err(CoreError::NotFound(_))
    ));
}

#[test]
fn info_includes_license_and_attribution() {
    let t = TestData::with_fixtures();
    let d = registry::info(&t.db(), &t.paths, "test-zh-en").unwrap();
    assert_eq!(d.meta.license.as_deref(), Some("CC BY-SA 4.0"));
    assert_eq!(
        d.meta.attribution.as_deref(),
        Some("OfflineGloss test fixture")
    );
    assert!(d.meta.source_url.is_some());
}

#[test]
fn missing_file_is_pruned_from_listing() {
    let t = TestData::with_fixtures();
    std::fs::remove_file(t.paths.dictionaries_dir().join("test-en.ogdict")).unwrap();
    let listing = registry::list(&t.db(), &t.paths).unwrap();
    assert_eq!(listing.pruned, vec!["test-en".to_string()]);
    assert_eq!(listing.dictionaries.len(), 2);
}
