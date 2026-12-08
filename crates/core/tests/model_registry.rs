//! 002 T024: registry + install (data-model.md §2 Models.id, Models.origin, Models.path,
//! Models.sha256, Models.file_size, Models.meta; §6 "Model install").

use offlinegloss_core::CoreError;
use offlinegloss_core::cancel::CancelFlag;
use offlinegloss_core::llm::catalog::ModelCatalog;
use offlinegloss_core::llm::install::install_from_part;
use offlinegloss_core::llm::registry::{self, ModelOrigin, ModelStatus};
use offlinegloss_core::settings::Settings;
use offlinegloss_core::test_util::TestData;
use offlinegloss_core::test_util::llm::{model_catalog_json, publish_test_model};

struct Env {
    t: TestData,
    src: tempfile::TempDir,
    config: std::path::PathBuf,
}

fn env() -> Env {
    let t = TestData::new();
    let config = t.dir.path().join("config.toml");
    Env {
        t,
        src: tempfile::tempdir().unwrap(),
        config,
    }
}

fn download(e: &Env, m: &offlinegloss_core::llm::catalog::CatalogModel) -> std::path::PathBuf {
    let part = m.part_path(&e.t.paths);
    let file = m.url.rsplit('/').next().unwrap();
    std::fs::copy(e.src.path().join(file), &part).unwrap();
    part
}

#[test]
fn install_verifies_registers_and_activates_first_model() {
    let e = env();
    let db = e.t.db();
    let a = publish_test_model(e.src.path(), "http://127.0.0.1:1", "alpha", "1");
    let b = publish_test_model(e.src.path(), "http://127.0.0.1:1", "beta", "1");

    let part = download(&e, &a);
    let out = install_from_part(&db, &e.t.paths, &e.config, &a, &part, &CancelFlag::new()).unwrap();
    assert!(out.became_active);
    assert!(!part.exists());
    let row = registry::get(&db, "alpha").unwrap().unwrap();
    assert_eq!(row.origin, ModelOrigin::Catalog);
    assert_eq!(row.path, "alpha.gguf");
    assert_eq!(row.sha256.as_deref(), Some(a.sha256.as_str()));
    assert_eq!(row.file_size, a.file_size);
    assert_eq!(row.meta.arch, "qwen35");
    assert_eq!(row.meta.n_layer_kv, 2);
    assert!(e.t.paths.models_dir().join("alpha.gguf").exists());
    assert_eq!(
        Settings::load(&e.config).unwrap().model.active.as_deref(),
        Some("alpha")
    );

    let part = download(&e, &b);
    let out = install_from_part(&db, &e.t.paths, &e.config, &b, &part, &CancelFlag::new()).unwrap();
    assert!(!out.became_active, "an active model stays active");
    assert_eq!(
        Settings::load(&e.config).unwrap().model.active.as_deref(),
        Some("alpha")
    );
    assert_eq!(registry::list(&db).unwrap().len(), 2);
}

#[test]
fn checksum_mismatch_deletes_part() {
    let e = env();
    let db = e.t.db();
    let mut a = publish_test_model(e.src.path(), "http://127.0.0.1:1", "alpha", "1");
    let part = download(&e, &a);
    a.sha256 = "0".repeat(64);
    let err =
        install_from_part(&db, &e.t.paths, &e.config, &a, &part, &CancelFlag::new()).unwrap_err();
    assert!(matches!(err, CoreError::Integrity(_)));
    assert!(!part.exists());
    assert!(registry::list(&db).unwrap().is_empty());
}

#[test]
fn cancelled_install_keeps_part() {
    let e = env();
    let a = publish_test_model(e.src.path(), "http://127.0.0.1:1", "alpha", "1");
    let part = download(&e, &a);
    let cancel = CancelFlag::new();
    cancel.cancel();
    let err = install_from_part(&e.t.db(), &e.t.paths, &e.config, &a, &part, &cancel).unwrap_err();
    assert!(matches!(err, CoreError::Cancelled));
    assert!(part.exists());
}

#[test]
fn use_and_status() {
    let e = env();
    let db = e.t.db();
    let a = publish_test_model(e.src.path(), "http://127.0.0.1:1", "alpha", "1");
    let b = publish_test_model(e.src.path(), "http://127.0.0.1:1", "beta", "1");
    for m in [&a, &b] {
        let part = download(&e, m);
        install_from_part(&db, &e.t.paths, &e.config, m, &part, &CancelFlag::new()).unwrap();
    }
    registry::use_model(&db, &e.t.paths, &e.config, "beta").unwrap();
    let s = Settings::load(&e.config).unwrap();
    assert_eq!(registry::active(&db, &s).unwrap().unwrap().id, "beta");
    assert!(matches!(
        registry::use_model(&db, &e.t.paths, &e.config, "nope"),
        Err(CoreError::NotFound(_))
    ));

    let catalog = ModelCatalog::parse(&model_catalog_json(&[a.clone(), b.clone()])).unwrap();
    let row = registry::get(&db, "alpha").unwrap().unwrap();
    assert_eq!(
        registry::status(&row, &e.t.paths, Some(&catalog)),
        ModelStatus::Ready
    );

    let mut newer = a.clone();
    newer.version = "2".into();
    let catalog2 = ModelCatalog::parse(&model_catalog_json(&[newer])).unwrap();
    assert_eq!(
        registry::status(&row, &e.t.paths, Some(&catalog2)),
        ModelStatus::UpdateAvailable
    );

    std::fs::remove_file(row.file_path(&e.t.paths)).unwrap();
    assert!(matches!(
        registry::status(&row, &e.t.paths, None),
        ModelStatus::Broken(_)
    ));
    assert!(registry::use_model(&db, &e.t.paths, &e.config, "alpha").is_err());

    // An active id that is not installed means no active model.
    registry::set_active(&e.config, Some("ghost")).unwrap();
    let s = Settings::load(&e.config).unwrap();
    assert!(registry::active(&db, &s).unwrap().is_none());
}
