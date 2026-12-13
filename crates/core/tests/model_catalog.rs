//! 002 T023: model catalog (data-model.md §1 CatalogModel.id, CatalogModel.url,
//! CatalogModel.sha256, CatalogModel.recommended_for, CatalogModel.mem_required,
//! CatalogModel.default, CatalogModel.version).
//! 007 T003/T004: catalog format 2 (specs/007-model-choices data-model.md §1
//! CatalogModel.kind, CatalogModel.prompt_format, CatalogModel.speed, CatalogModel.ttft_ms,
//! CatalogModel.note) and the format-1 copy for 002 binaries (research R9).

use offlinegloss_core::llm::catalog::{self, CatalogStatus, ModelCatalog};
use offlinegloss_core::llm::catalog::{SizeTier, SpeedClass};
use offlinegloss_core::llm::gguf::ModelMeta;
use offlinegloss_core::llm::memory::{self, Fit};
use offlinegloss_core::llm::registry::{self, ModelOrigin};
use offlinegloss_core::llm::{ModelKind, PromptFormat};
use offlinegloss_core::sysmem::DeviceClass;
use offlinegloss_core::sysmem::MachineClass;
use offlinegloss_core::test_util::TestData;
use offlinegloss_core::test_util::llm::{model_catalog_json, publish_test_model};

const GIB: u64 = 1 << 30;

#[test]
fn builtin_catalog_is_valid_and_pinned() {
    let c = ModelCatalog::builtin();
    assert_eq!(c.format, 2);
    assert_eq!(
        c.models.len(),
        5,
        "002's three models, Gemma 4 E4B, MADLAD-400 3B"
    );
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
        if m.id == "madlad400-3b-q4km" {
            assert_eq!(
                (m.kind, m.prompt_format, m.default),
                (ModelKind::Translation, PromptFormat::LangTag, false)
            );
            assert!(m.note.is_some());
            // Speed figures come from its full eval with the CLI (007 T043).
            continue;
        }
        assert_eq!(m.kind, ModelKind::General, "{}", m.id);
        assert_eq!(m.prompt_format, PromptFormat::Chat, "{}", m.id);
        let speed = m.speed.as_ref().expect("speed figures");
        assert!(
            speed.cpu.unwrap() > 0.0 && speed.apple_estimated,
            "{}",
            m.id
        );
        assert!(m.ttft_ms.as_ref().unwrap().cpu.unwrap() > 0, "{}", m.id);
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
    // 007 (data-model.md §2 recommended): the suitable default, else the first suitable
    // general model in catalog order, else none.
    let c = ModelCatalog::builtin();
    let rec = |class, total| c.recommended(class, total).map(|m| m.id.as_str());
    assert_eq!(
        rec(DeviceClass::Desktop, 16 * GIB),
        Some("gemma-4-e2b-q4km")
    );
    assert_eq!(rec(DeviceClass::Desktop, 8 * GIB), Some("qwen3.5-2b-q4km"));
    assert_eq!(rec(DeviceClass::Phone, 8 * GIB), Some("qwen3.5-2b-q4km"));
    assert_eq!(rec(DeviceClass::Desktop, 4 * GIB), None);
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
            kind: Default::default(),
            prompt_format: Default::default(),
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

// ------------------------------------------------------------------ 007: format 2

fn v2_doc() -> serde_json::Value {
    serde_json::from_str(include_str!("../src/llm/models-v2.json")).unwrap()
}

fn v2_with(f: impl FnOnce(&mut serde_json::Value)) -> String {
    let mut doc = v2_doc();
    f(&mut doc["models"][0]);
    doc.to_string()
}

#[test]
fn builtin_v2_matches_the_schema_file() {
    let schema: serde_json::Value = serde_json::from_str(include_str!(
        "../../../specs/007-model-choices/contracts/models-catalog-v2.schema.json"
    ))
    .unwrap();
    let allowed = schema["$defs"]["model"]["properties"].as_object().unwrap();
    for m in v2_doc()["models"].as_array().unwrap() {
        for k in m.as_object().unwrap().keys() {
            assert!(allowed.contains_key(k), "field {k} not in the v2 schema");
        }
    }
}

#[test]
fn format2_fields_default_when_absent() {
    let json = v2_with(|m| {
        let o = m.as_object_mut().unwrap();
        for k in ["kind", "prompt_format", "speed", "ttft_ms", "note"] {
            o.remove(k);
        }
    });
    let c = ModelCatalog::parse(&json).unwrap();
    let m = &c.models[0];
    assert_eq!(
        (m.kind, m.prompt_format),
        (ModelKind::General, PromptFormat::Chat)
    );
    assert!(m.speed.is_none() && m.ttft_ms.is_none() && m.note.is_none());
}

#[test]
fn format2_translation_model_and_note_parse() {
    let json = v2_with(|m| {
        m["kind"] = "translation".into();
        m["prompt_format"] = "lang_tag".into();
        m["default"] = false.into();
        m["note"] = "Fast, but a bit weaker for Russian and Chinese.".into();
        m["speed"] = serde_json::json!({"cpu": 8.7});
    });
    let mut doc: serde_json::Value = serde_json::from_str(&json).unwrap();
    // The phone default is the third entry; the first is no longer a default.
    doc["models"][1]["default"] = true.into();
    let c = ModelCatalog::parse(&doc.to_string()).unwrap();
    let m = &c.models[0];
    assert_eq!(
        (m.kind, m.prompt_format),
        (ModelKind::Translation, PromptFormat::LangTag)
    );
    assert_eq!(
        m.note.as_deref(),
        Some("Fast, but a bit weaker for Russian and Chinese.")
    );
    let speed = m.speed.as_ref().unwrap();
    assert_eq!(
        (speed.cpu, speed.apple, speed.apple_estimated),
        (Some(8.7), None, false)
    );
}

#[test]
fn format2_validation_rejects_bad_entries() {
    let bad = [
        // translation-only needs the lang_tag prompt format
        v2_with(|m| {
            m["kind"] = "translation".into();
            m["default"] = false.into();
        }),
        v2_with(|m| {
            m["kind"] = "translation".into();
            m["prompt_format"] = "chat".into();
            m["default"] = false.into();
        }),
        // a translation-only model is never a default
        v2_with(|m| {
            m["kind"] = "translation".into();
            m["prompt_format"] = "lang_tag".into();
        }),
        v2_with(|m| m["speed"]["cpu"] = 0.into()),
        v2_with(|m| m["speed"]["apple"] = (-1.5).into()),
        v2_with(|m| m["speed"]["extra"] = 1.into()),
        v2_with(|m| m["ttft_ms"]["cpu"] = 0.into()),
        v2_with(|m| m["note"] = "x".repeat(161).into()),
        v2_with(|m| m["note"] = "".into()),
        v2_with(|m| m["kind"] = "embedding".into()),
        v2_with(|m| m["prompt_format"] = "raw".into()),
    ];
    for (i, json) in bad.iter().enumerate() {
        assert!(ModelCatalog::parse(json).is_err(), "case {i} accepted");
    }
    assert!(ModelCatalog::parse(&v2_with(|m| m["note"] = "x".repeat(160).into())).is_ok());
}

#[test]
fn formats_1_and_2_only() {
    // 002's catalog still parses.
    let v1 = ModelCatalog::parse(include_str!("../src/llm/models.json")).unwrap();
    assert_eq!(v1.format, 1);
    assert!(v1.models.iter().all(|m| m.kind == ModelKind::General));
    // A format-1 document must not use format-2 fields (002 binaries would reject it).
    let mut doc: serde_json::Value =
        serde_json::from_str(include_str!("../src/llm/models.json")).unwrap();
    doc["models"][0]["kind"] = "general".into();
    assert!(ModelCatalog::parse(&doc.to_string()).is_err());
    let mut doc = v2_doc();
    doc["format"] = 3.into();
    assert!(ModelCatalog::parse(&doc.to_string()).is_err());
}

/// 002's `CatalogModel`, copied: strict, format 1 only (research R9).
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)]
struct V1Model {
    id: String,
    name: String,
    family: String,
    params_b: f64,
    version: String,
    file_size: u64,
    sha256: String,
    url: String,
    mem_required: u64,
    recommended_for: Vec<String>,
    langs: Vec<String>,
    license: String,
    attribution: String,
    source_url: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    default: bool,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)]
struct V1Catalog {
    format: u32,
    generated_at: String,
    models: Vec<V1Model>,
}

#[test]
fn format1_copy_is_generated_from_v2() {
    let v2 = ModelCatalog::builtin();
    let v1 = catalog::format1_from_v2(&v2);
    let text = v1.to_pretty_json();
    assert_eq!(
        text,
        include_str!("../src/llm/models.json"),
        "crates/core/src/llm/models.json is out of date: regenerate it from models-v2.json"
    );
    let strict: V1Catalog = serde_json::from_str(&text).unwrap();
    assert_eq!(strict.format, 1);
    assert_eq!(strict.generated_at, v2.generated_at);
    let general = v2.models.iter().filter(|m| m.kind.is_general()).count();
    assert_eq!(
        strict.models.len(),
        general,
        "translation models are left out"
    );
    assert_eq!(general, 4);
}

#[test]
fn format1_copy_drops_translation_models_and_new_fields() {
    let mut doc = v2_doc();
    let mut t = doc["models"][2].clone();
    t["id"] = "madlad-test".into();
    t["kind"] = "translation".into();
    t["prompt_format"] = "lang_tag".into();
    t["default"] = false.into();
    t["note"] = "backup".into();
    doc["models"].as_array_mut().unwrap().push(t);
    doc["models"][0]["note"] = "Strong for Chinese.".into();
    let v2 = ModelCatalog::parse(&doc.to_string()).unwrap();
    let v1 = catalog::format1_from_v2(&v2);
    assert_eq!(v1.format, 1);
    assert!(v1.models.iter().all(|m| m.id != "madlad-test"));
    let strict: V1Catalog = serde_json::from_str(&v1.to_pretty_json()).unwrap();
    let general = v2.models.iter().filter(|m| m.kind.is_general()).count();
    assert_eq!(strict.models.len(), general);
    assert!(ModelCatalog::parse(&v1.to_pretty_json()).is_ok());
}

// ------------------------------------------------------------------ 007 T013: tiers

#[test]
fn fit_ram_and_tiers() {
    let m = &ModelCatalog::builtin().models[0];
    let expected = m.mem_required as f64 / 0.85 + catalog::IDLE_DESKTOP_RESERVE as f64;
    assert!((m.fit_ram() as f64 - expected).abs() <= 1.0);
    assert_eq!(catalog::IDLE_DESKTOP_RESERVE, 5 * GIB / 2);

    assert_eq!(SizeTier::for_fit(8 * GIB), SizeTier::Gb8);
    assert_eq!(SizeTier::for_fit(8 * GIB + 1), SizeTier::Gb16);
    assert_eq!(SizeTier::for_fit(16 * GIB), SizeTier::Gb16);
    assert_eq!(SizeTier::for_fit(16 * GIB + 1), SizeTier::Above16);
    assert_eq!(SizeTier::Gb8.as_str(), "8GB");
    assert_eq!(SizeTier::Above16.label(), ">16 GB");

    let c = ModelCatalog::builtin();
    let tier = |id| c.get(id).unwrap().tier();
    assert_eq!(tier("gemma-4-e2b-q4km"), SizeTier::Gb16);
    assert_eq!(tier("qwen3.5-4b-q4km"), SizeTier::Gb16);
    assert_eq!(tier("qwen3.5-2b-q4km"), SizeTier::Gb8);
}

#[test]
fn suitability_needs_device_class_and_memory() {
    let m = ModelCatalog::builtin()
        .get("gemma-4-e2b-q4km")
        .unwrap()
        .clone();
    let fit = m.fit_ram();
    assert!(m.suitable(DeviceClass::Desktop, fit));
    assert!(!m.suitable(DeviceClass::Desktop, fit - 1));
    assert!(
        !m.suitable(DeviceClass::Phone, 64 * GIB),
        "desktop-only model"
    );
}

#[test]
fn suitable_models_load_without_a_warning_on_an_idle_machine() {
    // SC-001: with an idle desktop using the reserve, the load check passes.
    let c = ModelCatalog::builtin();
    for total in [8 * GIB, 16 * GIB, 32 * GIB] {
        let available = total - catalog::IDLE_DESKTOP_RESERVE;
        for m in &c.models {
            if m.suitable(DeviceClass::Desktop, total) {
                assert_eq!(
                    memory::check(m.mem_required, available),
                    Fit::Ok,
                    "{} at {total}",
                    m.id
                );
            }
        }
    }
    // At 16 GiB the 002 models are suitable (FR-005: defaults keep their place).
    assert!(
        c.models
            .iter()
            .all(|m| m.suitable(DeviceClass::Desktop, 16 * GIB))
    );
}

#[test]
fn speed_class_and_words_per_second() {
    assert_eq!(SpeedClass::of(8.0), SpeedClass::Fast);
    assert_eq!(SpeedClass::of(7.99), SpeedClass::Usable);
    assert_eq!(SpeedClass::of(4.0), SpeedClass::Usable);
    assert_eq!(SpeedClass::of(3.99), SpeedClass::Slow);
    assert_eq!(SpeedClass::Slow.as_str(), "slow");

    let c = ModelCatalog::builtin();
    let gemma = c.get("gemma-4-e2b-q4km").unwrap();
    let cpu = gemma.speed_here(MachineClass::Cpu).unwrap();
    assert_eq!(cpu.tokens_per_s, 10.8);
    assert!((cpu.words_per_s - 8.1).abs() < 1e-9);
    assert_eq!((cpu.class, cpu.estimated), (SpeedClass::Fast, false));
    let apple = gemma.speed_here(MachineClass::Apple).unwrap();
    assert_eq!((apple.tokens_per_s, apple.estimated), (21.6, true));

    let mut m = gemma.clone();
    m.speed = None;
    assert!(m.speed_here(MachineClass::Cpu).is_none());
    m.speed = Some(catalog::SpeedRef {
        cpu: Some(3.0),
        ..Default::default()
    });
    assert_eq!(
        m.speed_here(MachineClass::Cpu).unwrap().class,
        SpeedClass::Slow
    );
    assert!(m.speed_here(MachineClass::Apple).is_none());
}
