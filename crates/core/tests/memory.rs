//! 002 T054: memory estimate and check (FR-008, SC-006; data-model.md §4, research R4).

use offlinegloss_core::llm::catalog::ModelCatalog;
use offlinegloss_core::llm::gguf;
use offlinegloss_core::llm::memory::{Fit, check, estimate, estimate_file};
use offlinegloss_core::llm::registry::{InstalledModel, ModelOrigin};
use offlinegloss_core::test_util::llm::TestGguf;

const MIB: u64 = 1 << 20;

fn model(origin: ModelOrigin, id: &str, version: &str, g: &TestGguf) -> InstalledModel {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("m.gguf");
    let size = g.write(&path);
    InstalledModel {
        id: id.into(),
        origin,
        path: path.to_string_lossy().into(),
        name: "m".into(),
        version: version.into(),
        file_size: size,
        sha256: None,
        meta: gguf::read(&path).unwrap().meta,
        installed_at: "2026-12-08T00:00:00Z".into(),
    }
}

#[test]
fn catalog_model_uses_measured_mem_required() {
    let catalog = ModelCatalog::builtin();
    let item = catalog.get("qwen3.5-2b-q4km").unwrap();
    let m = model(
        ModelOrigin::Catalog,
        &item.id,
        &item.version,
        &TestGguf::qwen35("q"),
    );
    assert_eq!(estimate(&m, Some(&catalog), 4096), item.mem_required);
    // Another version than the catalog's: the formula is used instead.
    let old = InstalledModel {
        version: "2000-01-01".into(),
        ..m.clone()
    };
    assert_eq!(
        estimate(&old, Some(&catalog), 4096),
        estimate_file(m.file_size, &m.meta, 4096)
    );
}

#[test]
fn imported_model_uses_the_formula() {
    let m = model(
        ModelOrigin::File,
        "file-q",
        "file-x",
        &TestGguf::qwen35("q"),
    );
    // qwen35: 8 blocks / full_attention_interval 4 = 2 KV layers × 4096 × 2 heads ×
    // (64 + 64) × 2 bytes.
    assert_eq!(m.meta.n_layer_kv, 2);
    assert_eq!(m.meta.kv_bytes(4096), 4 * MIB);
    let small = estimate(&m, None, 4096);
    assert_eq!(
        small,
        m.file_size + 4 * MIB + 512 * MIB,
        "512 MiB compute floor"
    );

    // Large file: 0.7 × file wins over the floor.
    let file = 3_000 * MIB;
    let compute = (file as f64 * 0.7) as u64;
    assert_eq!(estimate_file(file, &m.meta, 4096), file + 4 * MIB + compute);
    // Context length scales the KV cache.
    assert_eq!(
        estimate_file(file, &m.meta, 8192) - estimate_file(file, &m.meta, 4096),
        4 * MIB
    );
}

#[test]
fn gemma4_counts_only_full_attention_layers() {
    let m = model(
        ModelOrigin::File,
        "file-g",
        "file-x",
        &TestGguf::gemma4("g"),
    );
    assert!(m.meta.n_layer_kv < m.meta.n_layer, "{:?}", m.meta);
}

#[test]
fn thresholds() {
    let avail = 1_000_000_000;
    assert_eq!(check(850_000_000, avail), Fit::Ok);
    assert_eq!(check(850_000_001, avail), Fit::Warn);
    assert_eq!(check(avail, avail), Fit::Warn);
    assert_eq!(check(avail + 1, avail), Fit::Refuse);
    assert_eq!(check(1, 0), Fit::Refuse);
}

#[test]
fn refused_at_every_level_below_the_need() {
    // SC-006: sweep simulated available memory; a load is allowed exactly when need ≤ available.
    let need = 2_370_000_000u64;
    for avail in (0..=6_000_000_000u64).step_by(50_000_000) {
        let fit = check(need, avail);
        assert_eq!(fit == Fit::Refuse, need > avail, "avail {avail}");
    }
}
