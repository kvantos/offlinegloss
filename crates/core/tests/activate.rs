//! T012: shared activation (data-model.md §5).

use offlinegloss_core::CoreError;
use offlinegloss_core::cancel::CancelFlag;
use offlinegloss_core::dict::activate::activate;
use offlinegloss_core::dict::registry;
use offlinegloss_core::test_util::{TestData, entry, sense, test_meta, write_dict};

fn tmp_dict(t: &TestData, id: &str, version: &str) -> std::path::PathBuf {
    let tmp = t
        .paths
        .partial_dir()
        .join(format!("{id}-{version}.ogdict.tmp"));
    let mut meta = test_meta(id, "Name", "en", "en");
    meta.version = version.into();
    write_dict(
        &tmp,
        meta,
        &[(
            entry("word", &[], None, "noun", vec![sense("gloss", None)]),
            vec![],
        )],
    )
    .unwrap();
    tmp
}

#[test]
fn activates_and_registers() {
    let t = TestData::new();
    let db = t.db();
    let tmp = tmp_dict(&t, "abc", "1");
    let meta = activate(&db, &t.paths, &tmp, Some("abc"), false, &CancelFlag::new()).unwrap();
    assert_eq!(meta.id, "abc");
    assert!(!tmp.exists());
    assert!(t.paths.dictionaries_dir().join("abc.ogdict").is_file());
    let d = registry::get(&db, &t.paths, "abc").unwrap();
    assert_eq!((d.position, d.enabled, d.version.as_str()), (0, true, "1"));
    assert_eq!(d.origin, "catalog");
}

#[test]
fn invalid_file_is_removed() {
    let t = TestData::new();
    let db = t.db();
    let tmp = t.paths.partial_dir().join("bad.ogdict.tmp");
    std::fs::write(&tmp, b"garbage").unwrap();
    let err = activate(&db, &t.paths, &tmp, None, false, &CancelFlag::new()).unwrap_err();
    assert!(matches!(err, CoreError::InvalidData { .. }));
    assert!(!tmp.exists());
    assert!(
        registry::list(&db, &t.paths)
            .unwrap()
            .dictionaries
            .is_empty()
    );
}

#[test]
fn expected_id_mismatch_is_rejected() {
    let t = TestData::new();
    let db = t.db();
    let tmp = tmp_dict(&t, "abc", "1");
    let err = activate(&db, &t.paths, &tmp, Some("xyz"), false, &CancelFlag::new()).unwrap_err();
    assert!(matches!(err, CoreError::Integrity(_)));
    assert!(!tmp.exists());
}

#[test]
fn existing_without_replace_conflicts() {
    let t = TestData::new();
    let db = t.db();
    activate(
        &db,
        &t.paths,
        &tmp_dict(&t, "abc", "1"),
        None,
        false,
        &CancelFlag::new(),
    )
    .unwrap();
    let tmp = tmp_dict(&t, "abc", "2");
    let err = activate(&db, &t.paths, &tmp, None, false, &CancelFlag::new()).unwrap_err();
    assert!(matches!(err, CoreError::Conflict(_)));
    assert!(!tmp.exists());
    assert_eq!(registry::get(&db, &t.paths, "abc").unwrap().version, "1");
}

#[test]
fn replace_keeps_enabled_and_position() {
    let t = TestData::new();
    let db = t.db();
    let c = CancelFlag::new();
    activate(&db, &t.paths, &tmp_dict(&t, "aaa", "1"), None, false, &c).unwrap();
    activate(&db, &t.paths, &tmp_dict(&t, "bbb", "1"), None, false, &c).unwrap();
    db.conn()
        .execute("UPDATE dictionaries SET enabled = 0 WHERE id = 'bbb'", [])
        .unwrap();
    activate(
        &db,
        &t.paths,
        &tmp_dict(&t, "bbb", "2"),
        Some("bbb"),
        true,
        &c,
    )
    .unwrap();
    let d = registry::get(&db, &t.paths, "bbb").unwrap();
    assert_eq!((d.version.as_str(), d.enabled, d.position), ("2", false, 1));
    assert_eq!(d.meta.version, "2");
}

#[test]
fn cancellation_leaves_nothing() {
    let t = TestData::new();
    let db = t.db();
    let tmp = tmp_dict(&t, "abc", "1");
    let c = CancelFlag::new();
    c.cancel();
    let err = activate(&db, &t.paths, &tmp, None, false, &c).unwrap_err();
    assert!(matches!(err, CoreError::Cancelled));
    assert!(!tmp.exists());
    assert!(!registry::exists(&db, "abc").unwrap());
}
