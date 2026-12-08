//! 002 T023: model catalog (data-model.md §1 CatalogModel.id, CatalogModel.url,
//! CatalogModel.sha256, CatalogModel.recommended_for, CatalogModel.mem_required,
//! CatalogModel.default, CatalogModel.version).

use offlinegloss_core::llm::catalog::{self, CatalogStatus, ModelCatalog};
use offlinegloss_core::llm::gguf::ModelMeta;
use offlinegloss_core::llm::registry::{self, ModelOrigin};
use offlinegloss_core::sysmem::DeviceClass;
use offlinegloss_core::test_util::TestData;
use offlinegloss_core::test_util::llm::{model_catalog_json, publish_test_model};

const GB: u64 = 1_000_000_000;

#[test]
fn builtin_catalog_is_valid_and_pinned() {
    let c = ModelCatalog::builtin();
    assert_eq!(c.format, 1);
    assert_eq!(c.models.len(), 3);
    for m in &c.models {
        assert!(
            catalog::is_pinned_url(&m.url) && m.url.starts_with("https://huggingface.co/"),
            "{}: {}",
            m.id,
            m.url
        );
        let commit = m.url.split('/').nth(6).unwrap();
        assert_eq!(commit.len(), 40, "{}", m.id);
        assert_eq!(m.langs.len(), 3);
        assert!(!m.license.is_empty() && !m.attribution.is_empty());
    }
    assert_eq!(
        c.default_for(DeviceClass::Desktop).unwrap().id,
        "gemma-4-e2b-q4km"
    );
    assert_eq!(
        c.default_for(DeviceClass::Phone).unwrap().id,
        "qwen3.5-2b-q4km"
    );
}

#[test]
fn builtin_catalog_matches_the_schema_file() {
    // The schema in contracts/ lists the allowed fields; the built-in copy must not use others.
    let schema: serde_json::Value = serde_json::from_str(include_str!(
        "../../../specs/002-local-llm/contracts/models-catalog.schema.json"
    ))
    .unwrap();
    let allowed = schema["$defs"]["model"]["properties"].as_object().unwrap();
    let required: Vec<&str> = schema["$defs"]["model"]["required"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    let doc: serde_json::Value =
        serde_json::from_str(include_str!("../src/llm/models.json")).unwrap();
    for m in doc["models"].as_array().unwrap() {
        let obj = m.as_object().unwrap();
        for k in obj.keys() {
            assert!(allowed.contains_key(k), "field {k} not in schema");
        }
        for r in &required {
            assert!(obj.contains_key(*r), "missing {r}");
        }
    }
}

fn with_model(f: impl FnOnce(&mut serde_json::Value)) -> String {
    let mut doc: serde_json::Value =
        serde_json::from_str(include_str!("../src/llm/models.json")).unwrap();
    f(&mut doc["models"][0]);
    doc.to_string()
}

#[test]
fn validation_rejects_bad_entries() {
    let bad = [
        with_model(|m| m["id"] = "Bad_ID".into()),
        with_model(|m| m["sha256"] = "abc".into()),
        with_model(|m| m["url"] = "http://example.org/x.gguf".into()),
        with_model(|m| {
            m["url"] = "https://huggingface.co/a/b/resolve/main/x.gguf".into();
        }),
        with_model(|m| m["recommended_for"] = serde_json::json!([])),
        with_model(|m| m["license"] = "".into()),
        with_model(|m| m["extra"] = 1.into()),
        // second desktop default
        with_model(|m| m["id"] = "qwen3.5-4b-q4km".into()),
    ];
    for (i, json) in bad.iter().enumerate() {
        assert!(ModelCatalog::parse(json).is_err(), "case {i} accepted");
    }
    let mut two_defaults: serde_json::Value =
        serde_json::from_str(include_str!("../src/llm/models.json")).unwrap();
    two_defaults["models"][1]["default"] = true.into();
    assert!(ModelCatalog::parse(&two_defaults.to_string()).is_err());
}

#[test]
fn recommendation_rule() {
    let c = ModelCatalog::builtin();
    let gemma = c.get("gemma-4-e2b-q4km").unwrap();
    let small = c.get("qwen3.5-2b-q4km").unwrap();
    assert!(gemma.is_recommended(DeviceClass::Desktop, 16 * GB));
    assert!(
        !gemma.is_recommended(DeviceClass::Desktop, 8 * GB),
        "5.1 GB > 60 % of 8 GB"
    );
    assert!(!gemma.is_recommended(DeviceClass::Phone, 16 * GB));
    assert!(small.is_recommended(DeviceClass::Phone, 6 * GB));
    assert!(small.is_recommended(DeviceClass::Desktop, 8 * GB));
}

#[test]
fn status_and_newer_cache() {
    let t = TestData::new();
    let dir = tempfile::tempdir().unwrap();
    let m = publish_test_model(dir.path(), "http://127.0.0.1:1", "tiny", "1");
    let fetched = ModelCatalog::parse(&model_catalog_json(std::slice::from_ref(&m))).unwrap();

    // Not newer than the built-in catalog → built-in is used.
    let mut old = fetched.clone();
    old.generated_at = "2020-01-01T00:00:00Z".into();
    catalog::save_cache(&t.paths, "u", &old).unwrap();
    assert_eq!(catalog::effective(&t.paths), ModelCatalog::builtin());
    catalog::save_cache(&t.paths, "u", &fetched).unwrap();
    assert_eq!(catalog::effective(&t.paths), fetched);

    assert_eq!(
        catalog::status(&m, &[], &t.paths),
        CatalogStatus::NotInstalled
    );
    std::fs::write(m.part_path(&t.paths), b"x").unwrap();
    assert_eq!(catalog::status(&m, &[], &t.paths), CatalogStatus::Partial);

    let mut row = registry::catalog_row(
        &m,
        ModelMeta {
            arch: "qwen35".into(),
            n_layer: 1,
            n_layer_kv: 1,
            n_head_kv: 1,
            key_length: 1,
            value_length: 1,
            n_ctx_train: 1,
            has_chat_template: true,
        },
        1,
    );
    assert_eq!(
        catalog::status(&m, &[row.clone()], &t.paths),
        CatalogStatus::Installed
    );
    row.version = "0".into();
    assert_eq!(
        catalog::status(&m, &[row.clone()], &t.paths),
        CatalogStatus::UpdateAvailable
    );
    row.origin = ModelOrigin::File;
    assert_eq!(
        catalog::status(&m, &[row], &t.paths),
        CatalogStatus::Installed
    );
}
