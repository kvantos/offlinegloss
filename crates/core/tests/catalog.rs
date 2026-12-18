//! T032: catalog parsing/validation and status (data-model.md §4).

use offlinegloss_core::CoreError;
use offlinegloss_core::dict::catalog::{self, Catalog, ItemStatus, status};
use offlinegloss_core::dict::registry;
use offlinegloss_core::test_util::{
    TestData, catalog_json, entry, install_dict, publish_fixture, sense, test_meta,
};

fn valid_item(t: &TestData) -> offlinegloss_core::dict::catalog::CatalogItem {
    let mut item = publish_fixture(t.dir.path(), "https://example.org/d", "cat-a", "1");
    item.url = "https://example.org/d/cat-a-1.ogdict.zst".into();
    item
}

#[test]
fn parses_valid_catalog() {
    let t = TestData::new();
    let item = valid_item(&t);
    let c = Catalog::parse(&catalog_json(std::slice::from_ref(&item))).unwrap();
    assert_eq!(c.dictionaries, vec![item]);
    assert!(c.get("cat-a").is_some());
}

fn assert_rejected(json: &str, needle: &str) {
    match Catalog::parse(json) {
        Err(CoreError::InvalidData { reason, .. }) => assert!(reason.contains(needle), "{reason}"),
        other => panic!("expected rejection containing '{needle}', got {other:?}"),
    }
}

#[test]
fn rejects_schema_violations() {
    let t = TestData::new();
    let base = valid_item(&t);
    type Mutation = Box<dyn Fn(&mut serde_json::Value)>;
    let cases: Vec<(Mutation, &str)> = vec![
        (Box::new(|v| v["id"] = "Bad_ID".into()), "id must match"),
        (Box::new(|v| v["sha256"] = "abc".into()), "sha256"),
        (Box::new(|v| v["sha256"] = "A".repeat(64).into()), "sha256"),
        (
            Box::new(|v| v["url"] = "http://example.org/x".into()),
            "https",
        ),
        (
            Box::new(|v| v["source_langs"] = serde_json::json!([])),
            "source_langs",
        ),
        (
            Box::new(|v| v["target_langs"] = serde_json::json!(["de"])),
            "unknown variant",
        ),
        (Box::new(|v| v["name"] = " ".into()), "name"),
        (Box::new(|v| v["entries"] = 0.into()), "at least 1"),
        (
            Box::new(|v| {
                v.as_object_mut().unwrap().remove("license");
            }),
            "license",
        ),
    ];
    for (mutate, needle) in cases {
        let mut v = serde_json::to_value(&base).unwrap();
        mutate(&mut v);
        let doc = serde_json::json!({"format": 1, "generated_at": "x", "dictionaries": [v]});
        assert_rejected(&doc.to_string(), needle);
    }
}

#[test]
fn rejects_duplicates_and_unknown_format() {
    let t = TestData::new();
    let item = valid_item(&t);
    assert_rejected(&catalog_json(&[item.clone(), item.clone()]), "duplicate");
    let mut v: serde_json::Value = serde_json::from_str(&catalog_json(&[item])).unwrap();
    v["format"] = 2.into();
    assert_rejected(&v.to_string(), "format");
}

#[test]
fn loopback_http_is_allowed_for_local_servers() {
    let t = TestData::new();
    let item = publish_fixture(t.dir.path(), "http://127.0.0.1:9", "cat-a", "1");
    assert!(Catalog::parse(&catalog_json(&[item])).is_ok());
}

#[test]
fn status_computation() {
    let t = TestData::new();
    let db = t.db();
    let item = valid_item(&t);
    let installed = |t: &TestData| registry::list(&t.db(), &t.paths).unwrap().dictionaries;

    assert_eq!(
        status(&item, &installed(&t), &t.paths),
        ItemStatus::NotInstalled
    );

    std::fs::write(item.part_path(&t.paths), b"partial").unwrap();
    assert_eq!(status(&item, &installed(&t), &t.paths), ItemStatus::Partial);
    std::fs::remove_file(item.part_path(&t.paths)).unwrap();

    let mut meta = test_meta("cat-a", "A", "zh", "en");
    meta.version = "1".into();
    install_dict(
        &t.paths,
        meta,
        &[(
            entry("书", &[], None, "noun", vec![sense("book", None)]),
            vec![],
        )],
    )
    .unwrap();
    assert_eq!(
        status(&item, &installed(&t), &t.paths),
        ItemStatus::Installed
    );

    let mut newer = item.clone();
    newer.version = "2".into();
    assert_eq!(
        status(&newer, &installed(&t), &t.paths),
        ItemStatus::UpdateAvailable
    );
    drop(db);
}

#[test]
fn cache_round_trip() {
    let t = TestData::new();
    assert!(catalog::load_cache(&t.paths).is_none());
    let c = Catalog::parse(&catalog_json(&[valid_item(&t)])).unwrap();
    let saved = catalog::save_cache(&t.paths, "https://example.org/catalog.json", &c).unwrap();
    let loaded = catalog::load_cache(&t.paths).unwrap();
    assert_eq!(loaded, saved);
    std::fs::write(t.paths.catalog_cache(), "{broken").unwrap();
    assert!(catalog::load_cache(&t.paths).is_none());
}

// 009 T005: the optional item `kind` (specs/009-phrase-finder contracts/catalog.md).

#[test]
fn item_kind_is_optional_and_additive() {
    use offlinegloss_core::dict::ogdict::DictKind;

    let t = TestData::new();
    let item = valid_item(&t);
    let json = catalog_json(std::slice::from_ref(&item));
    assert!(
        !json.contains("\"kind\""),
        "dictionaries are written without kind"
    );
    assert_eq!(
        Catalog::parse(&json).unwrap().dictionaries[0].kind,
        DictKind::Dictionary
    );

    let mut v: serde_json::Value = serde_json::from_str(&json).unwrap();
    v["dictionaries"][0]["kind"] = "thesaurus".into();
    let c = Catalog::parse(&v.to_string()).unwrap();
    assert_eq!(c.dictionaries[0].kind, DictKind::Thesaurus);
    assert_eq!(c.format, catalog::CATALOG_FORMAT);

    // A kind of a newer build does not reject the whole catalog.
    v["dictionaries"][0]["kind"] = "corpus".into();
    let c = Catalog::parse(&v.to_string()).unwrap();
    assert_eq!(c.dictionaries[0].kind, DictKind::Other);
}
