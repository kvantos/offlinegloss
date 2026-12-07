//! T033: install/update pipeline on local files (data-model.md §5).

use std::fs;

use offlinegloss_core::CoreError;
use offlinegloss_core::cancel::CancelFlag;
use offlinegloss_core::dict::catalog::CatalogItem;
use offlinegloss_core::dict::install::install_from_part;
use offlinegloss_core::dict::registry;
use offlinegloss_core::test_util::{TestData, publish_fixture};

/// Places the published fixture where a finished download would be.
fn downloaded(t: &TestData, id: &str, version: &str) -> CatalogItem {
    let item = publish_fixture(t.dir.path(), "https://example.org", id, version);
    fs::copy(
        t.dir.path().join(format!("{id}-{version}.ogdict.zst")),
        item.part_path(&t.paths),
    )
    .unwrap();
    item
}

fn partial_is_empty(t: &TestData) -> bool {
    fs::read_dir(t.paths.partial_dir())
        .unwrap()
        .next()
        .is_none()
}

#[test]
fn installs_and_cleans_up() {
    let t = TestData::new();
    let db = t.db();
    let item = downloaded(&t, "cat-a", "1");
    let meta = install_from_part(
        &db,
        &t.paths,
        &item,
        &item.part_path(&t.paths),
        &CancelFlag::new(),
    )
    .unwrap();
    assert_eq!((meta.id.as_str(), meta.version.as_str()), ("cat-a", "1"));
    assert!(partial_is_empty(&t));
    assert_eq!(
        registry::get(&db, &t.paths, "cat-a")
            .unwrap()
            .meta
            .entry_count,
        2
    );
}

#[test]
fn checksum_mismatch_deletes_part() {
    let t = TestData::new();
    let db = t.db();
    let mut item = downloaded(&t, "cat-a", "1");
    item.sha256 = "0".repeat(64);
    let err = install_from_part(
        &db,
        &t.paths,
        &item,
        &item.part_path(&t.paths),
        &CancelFlag::new(),
    )
    .unwrap_err();
    assert!(matches!(err, CoreError::Integrity(_)), "{err:?}");
    assert!(partial_is_empty(&t));
    assert!(!registry::exists(&db, "cat-a").unwrap());
}

#[test]
fn corrupt_zstd_leaves_nothing() {
    let t = TestData::new();
    let db = t.db();
    let mut item = downloaded(&t, "cat-a", "1");
    let part = item.part_path(&t.paths);
    fs::write(&part, b"not zstd at all").unwrap();
    item.sha256 = offlinegloss_core::dict::install::sha256_file(&part, &CancelFlag::new()).unwrap();
    let err = install_from_part(&db, &t.paths, &item, &part, &CancelFlag::new()).unwrap_err();
    assert!(matches!(err, CoreError::InvalidData { .. }), "{err:?}");
    assert!(partial_is_empty(&t));
    assert!(!registry::exists(&db, "cat-a").unwrap());
}

#[test]
fn id_mismatch_is_rejected() {
    let t = TestData::new();
    let db = t.db();
    let mut item = downloaded(&t, "cat-a", "1");
    let part = item.part_path(&t.paths);
    item.id = "other-id".into();
    let err = install_from_part(&db, &t.paths, &item, &part, &CancelFlag::new()).unwrap_err();
    assert!(matches!(err, CoreError::Integrity(_)), "{err:?}");
    assert!(!registry::exists(&db, "cat-a").unwrap());
    assert!(!t.paths.dictionaries_dir().join("cat-a.ogdict").exists());
}

#[test]
fn update_keeps_enabled_and_position() {
    let t = TestData::new();
    let db = t.db();
    let c = CancelFlag::new();
    for id in ["cat-a", "cat-b"] {
        let item = downloaded(&t, id, "1");
        install_from_part(&db, &t.paths, &item, &item.part_path(&t.paths), &c).unwrap();
    }
    registry::set_enabled(&db, "cat-b", false).unwrap();
    let v2 = downloaded(&t, "cat-b", "2");
    install_from_part(&db, &t.paths, &v2, &v2.part_path(&t.paths), &c).unwrap();
    let d = registry::get(&db, &t.paths, "cat-b").unwrap();
    assert_eq!((d.version.as_str(), d.enabled, d.position), ("2", false, 1));
    assert_eq!(d.meta.version, "2");
}

#[test]
fn cancellation_keeps_verified_part() {
    let t = TestData::new();
    let db = t.db();
    let item = downloaded(&t, "cat-a", "1");
    let c = CancelFlag::new();
    c.cancel();
    let err = install_from_part(&db, &t.paths, &item, &item.part_path(&t.paths), &c).unwrap_err();
    assert!(matches!(err, CoreError::Cancelled));
    assert!(item.part_path(&t.paths).exists());
    assert!(!registry::exists(&db, "cat-a").unwrap());
}

#[cfg(unix)]
#[test]
fn unwritable_partial_dir_leaves_no_dictionary() {
    use std::os::unix::fs::PermissionsExt;
    let t = TestData::new();
    let db = t.db();
    let item = downloaded(&t, "cat-a", "1");
    let partial = t.paths.partial_dir();
    fs::set_permissions(&partial, fs::Permissions::from_mode(0o555)).unwrap();
    if fs::write(partial.join("probe"), b"").is_ok() {
        return; // running as root
    }
    let err = install_from_part(
        &db,
        &t.paths,
        &item,
        &item.part_path(&t.paths),
        &CancelFlag::new(),
    );
    fs::set_permissions(&partial, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(matches!(err, Err(CoreError::NotWritable { .. })), "{err:?}");
    assert!(!registry::exists(&db, "cat-a").unwrap());
    assert!(!t.paths.dictionaries_dir().join("cat-a.ogdict").exists());
}
