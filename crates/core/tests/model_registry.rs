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

// ------------------------------------------------------------------ import / remove (T055)

mod import {
    use super::*;
    use offlinegloss_core::llm::registry::{ImportOptions, import, import_id, remove};
    use offlinegloss_core::test_util::llm::TestGguf;

    fn gguf(e: &Env, file: &str, g: &TestGguf) -> std::path::PathBuf {
        let p = e.src.path().join(file);
        g.write(&p);
        p
    }

    #[test]
    fn registers_by_absolute_path_without_touching_the_file() {
        let e = env();
        let db = e.t.db();
        let p = gguf(&e, "My Model Q4_K_M.gguf", &TestGguf::qwen35("Tiny Qwen"));
        let before = (
            std::fs::read(&p).unwrap(),
            std::fs::metadata(&p).unwrap().modified().unwrap(),
        );
        let out = import(&db, &e.config, &p, &ImportOptions::default()).unwrap();
        let m = out.model;
        assert_eq!(m.id, "file-my-model-q4-k-m");
        assert_eq!(m.origin, ModelOrigin::File);
        assert_eq!(m.path, std::fs::canonicalize(&p).unwrap().to_string_lossy());
        assert_eq!(m.name, "Tiny Qwen", "GGUF general.name");
        assert!(m.version.starts_with("file-20"), "{}", m.version);
        assert_eq!(m.sha256, None);
        assert!(out.became_active);
        let after = (
            std::fs::read(&p).unwrap(),
            std::fs::metadata(&p).unwrap().modified().unwrap(),
        );
        assert!(before == after, "file unchanged");
        assert_eq!(registry::status(&m, &e.t.paths, None), ModelStatus::Ready);

        // A second import does not take over the active model.
        let q = gguf(&e, "other.gguf", &TestGguf::gemma4("G"));
        let out = import(
            &db,
            &e.config,
            &q,
            &ImportOptions {
                id: Some("my-gemma".into()),
                name: Some("Mine".into()),
                replace: false,
            },
        )
        .unwrap();
        assert_eq!(
            (out.model.id.as_str(), out.model.name.as_str()),
            ("my-gemma", "Mine")
        );
        assert!(!out.became_active);
    }

    #[test]
    fn invalid_files_are_rejected_and_nothing_is_added() {
        let e = env();
        let db = e.t.db();
        let good = gguf(&e, "good.gguf", &TestGguf::qwen35("Q"));
        let bytes = std::fs::read(&good).unwrap();
        let truncated = e.src.path().join("truncated.gguf");
        std::fs::write(&truncated, &bytes[..bytes.len() - 100]).unwrap();
        let bad_magic = e.src.path().join("bad.gguf");
        std::fs::write(&bad_magic, b"GGML not a gguf file at all").unwrap();
        let mut g = TestGguf::qwen35("Q");
        g.remove("tokenizer.chat_template");
        let no_template = gguf(&e, "notemplate.gguf", &g);
        for (p, reason) in [
            (&truncated, "truncated"),
            (&bad_magic, ""),
            (&no_template, "chat template"),
            (&e.src.path().join("missing.gguf"), "cannot open"),
        ] {
            let err = import(&db, &e.config, p, &ImportOptions::default()).unwrap_err();
            assert_eq!(err.code(), "data", "{p:?}: {err}");
            assert!(err.to_string().contains(reason), "{p:?}: {err}");
        }
        assert!(registry::list(&db).unwrap().is_empty());
        let err = import(
            &db,
            &e.config,
            &good,
            &ImportOptions {
                id: Some("Bad Id".into()),
                ..Default::default()
            },
        )
        .unwrap_err();
        assert_eq!(err.code(), "usage");
    }

    #[test]
    fn existing_id_conflicts_unless_replace() {
        let e = env();
        let db = e.t.db();
        let a = gguf(&e, "model.gguf", &TestGguf::qwen35("A"));
        import(&db, &e.config, &a, &ImportOptions::default()).unwrap();
        let err = import(&db, &e.config, &a, &ImportOptions::default()).unwrap_err();
        assert!(matches!(err, CoreError::Conflict(_)), "{err}");
        let out = import(
            &db,
            &e.config,
            &a,
            &ImportOptions {
                name: Some("Renamed".into()),
                replace: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(out.model.name, "Renamed");
        assert_eq!(registry::list(&db).unwrap().len(), 1);

        // A catalog model is never replaced by an import.
        let c = publish_test_model(e.src.path(), "http://127.0.0.1:1", "cat", "1");
        let part = download(&e, &c);
        install_from_part(&db, &e.t.paths, &e.config, &c, &part, &CancelFlag::new()).unwrap();
        let err = import(
            &db,
            &e.config,
            &a,
            &ImportOptions {
                id: Some("cat".into()),
                replace: true,
                ..Default::default()
            },
        )
        .unwrap_err();
        assert!(matches!(err, CoreError::Conflict(_)), "{err}");
    }

    #[test]
    fn remove_deletes_catalog_files_but_only_unregisters_imports() {
        let e = env();
        let db = e.t.db();
        let c = publish_test_model(e.src.path(), "http://127.0.0.1:1", "cat", "1");
        let part = download(&e, &c);
        install_from_part(&db, &e.t.paths, &e.config, &c, &part, &CancelFlag::new()).unwrap();
        // Partial downloads of this model go too; those of a longer id stay.
        let partial = e.t.paths.models_partial_dir();
        std::fs::write(partial.join("cat-2.gguf.part"), b"x").unwrap();
        std::fs::write(partial.join("cat-q4-1.gguf.part"), b"x").unwrap();
        let file = e.t.paths.models_dir().join("cat.gguf");
        assert!(file.exists());
        assert_eq!(
            Settings::load(&e.config).unwrap().model.active.as_deref(),
            Some("cat")
        );

        remove(&db, &e.t.paths, &e.config, "cat").unwrap();
        assert!(!file.exists());
        assert!(!partial.join("cat-2.gguf.part").exists());
        assert!(partial.join("cat-q4-1.gguf.part").exists());
        assert_eq!(Settings::load(&e.config).unwrap().model.active, None);

        let p = gguf(&e, "mine.gguf", &TestGguf::qwen35("M"));
        import(&db, &e.config, &p, &ImportOptions::default()).unwrap();
        remove(&db, &e.t.paths, &e.config, "file-mine").unwrap();
        assert!(p.exists(), "imported files are never deleted");
        assert!(registry::list(&db).unwrap().is_empty());
        let err = remove(&db, &e.t.paths, &e.config, "file-mine").unwrap_err();
        assert_eq!(err.code(), "not_found");
    }

    #[test]
    fn missing_or_resized_file_is_broken_and_catalog_change_is_an_update() {
        let e = env();
        let db = e.t.db();
        let p = gguf(&e, "mine.gguf", &TestGguf::qwen35("M"));
        let m = import(&db, &e.config, &p, &ImportOptions::default())
            .unwrap()
            .model;
        std::fs::OpenOptions::new()
            .append(true)
            .open(&p)
            .unwrap()
            .set_len(10)
            .unwrap();
        assert!(
            matches!(registry::status(&m, &e.t.paths, None), ModelStatus::Broken(r) if r.contains("changed size"))
        );
        std::fs::remove_file(&p).unwrap();
        assert!(
            matches!(registry::status(&m, &e.t.paths, None), ModelStatus::Broken(r) if r.contains("missing"))
        );

        let c1 = publish_test_model(e.src.path(), "http://127.0.0.1:1", "cat", "1");
        let part = download(&e, &c1);
        let m = install_from_part(&db, &e.t.paths, &e.config, &c1, &part, &CancelFlag::new())
            .unwrap()
            .model;
        let c2 = publish_test_model(e.src.path(), "http://127.0.0.1:1", "cat", "2");
        let catalog = ModelCatalog::parse(&model_catalog_json(&[c2])).unwrap();
        assert_eq!(
            registry::status(&m, &e.t.paths, Some(&catalog)),
            ModelStatus::UpdateAvailable
        );
    }

    #[test]
    fn ids_from_file_names() {
        assert_eq!(import_id("Qwen3.5-2B-Q4_K_M"), "file-qwen3.5-2b-q4-k-m");
        assert_eq!(import_id("модель"), "file-model");
        assert_eq!(import_id("__x__"), "file-x");
        assert!(import_id(&"a".repeat(100)).len() <= 64);
    }
}

/// 007 T010: kind and prompt format live in `models.meta` (specs/007-model-choices
/// data-model.md §4); rows written by 002 read as general/chat.
#[test]
fn meta_stores_kind_and_prompt_format() {
    use offlinegloss_core::llm::{ModelKind, PromptFormat};
    let e = env();
    let db = e.t.db();
    let mut m = publish_test_model(e.src.path(), "http://127.0.0.1:1", "transl", "1");
    m.kind = ModelKind::Translation;
    m.prompt_format = PromptFormat::LangTag;
    let meta = offlinegloss_core::llm::gguf::read(&e.src.path().join("transl-1.gguf"))
        .unwrap()
        .meta;
    assert_eq!(
        meta.kind,
        ModelKind::General,
        "a GGUF read alone is general"
    );
    let row = registry::catalog_row(&m, meta, 1);
    registry::upsert(&db, &row).unwrap();
    let back = registry::get(&db, "transl").unwrap().unwrap();
    assert_eq!(
        (back.meta.kind, back.meta.prompt_format),
        (ModelKind::Translation, PromptFormat::LangTag)
    );

    // A 002 row: meta JSON without the new keys.
    let mut old: serde_json::Value = serde_json::to_value(&back.meta).unwrap();
    old.as_object_mut().unwrap().remove("kind");
    old.as_object_mut().unwrap().remove("prompt_format");
    db.conn()
        .execute(
            "UPDATE models SET meta = ?1 WHERE id = 'transl'",
            [old.to_string()],
        )
        .unwrap();
    let back = registry::get(&db, "transl").unwrap().unwrap();
    assert_eq!(
        (back.meta.kind, back.meta.prompt_format),
        (ModelKind::General, PromptFormat::Chat)
    );
}

// ------------------------------------------------------------------ 007 US2 (T027)

mod roles {
    use super::*;
    use offlinegloss_core::lang::Lang;
    use offlinegloss_core::llm::LlmError;
    use offlinegloss_core::llm::registry::{ChoiceReason, UseFor};
    use offlinegloss_core::test_util::llm::{install_test_model, install_test_translation_model};

    fn settings(e: &Env) -> Settings {
        Settings::load(&e.config).unwrap()
    }

    fn translate(
        e: &Env,
        explicit: Option<&str>,
        from: Lang,
        to: Lang,
    ) -> Result<(String, ChoiceReason, Vec<String>), LlmError> {
        let db = e.t.db();
        registry::choose_translate(
            &db,
            &e.t.paths,
            &settings(e),
            &ModelCatalog::builtin(),
            explicit,
            Some(from),
            Some(to),
        )
        .map(|c| (c.model.id, c.reason, c.notes))
    }

    fn explain(e: &Env, explicit: Option<&str>) -> Result<(String, ChoiceReason), LlmError> {
        let db = e.t.db();
        registry::choose_explain(&db, &e.t.paths, &settings(e), explicit, None)
            .map(|c| (c.model.id, c.reason))
    }

    #[test]
    fn first_installed_model_of_each_kind_takes_its_role() {
        let e = env();
        install_test_translation_model(&e.t.paths, &e.config, "transl");
        let s = settings(&e);
        assert_eq!(s.translate.model.as_deref(), Some("transl"));
        assert_eq!(
            s.model.active, None,
            "a translation model never becomes model.active"
        );
        install_test_model(&e.t.paths, &e.config, "gen");
        let s = settings(&e);
        assert_eq!(s.model.active.as_deref(), Some("gen"));
        assert_eq!(s.translate.model.as_deref(), Some("transl"));
        install_test_translation_model(&e.t.paths, &e.config, "transl2");
        assert_eq!(settings(&e).translate.model.as_deref(), Some("transl"));
    }

    #[test]
    fn translate_and_explain_resolution() {
        let e = env();
        install_test_model(&e.t.paths, &e.config, "gen");
        assert_eq!(
            translate(&e, None, Lang::Ru, Lang::En).unwrap(),
            ("gen".into(), ChoiceReason::Active, vec![])
        );
        install_test_translation_model(&e.t.paths, &e.config, "transl");
        assert_eq!(
            translate(&e, None, Lang::Ru, Lang::En).unwrap(),
            ("transl".into(), ChoiceReason::Translate, vec![])
        );
        assert_eq!(
            translate(&e, Some("gen"), Lang::Ru, Lang::En).unwrap().1,
            ChoiceReason::Explicit
        );
        assert_eq!(
            explain(&e, None).unwrap(),
            ("gen".into(), ChoiceReason::Active)
        );
        assert_eq!(ChoiceReason::Translate.as_str(), "translate");

        // Explain never uses a translation-only model.
        let err = explain(&e, Some("transl")).unwrap_err();
        assert_eq!(err.code(), "model_needed");
        assert!(err.to_string().contains("translation-only"), "{err}");
    }

    #[test]
    fn explain_with_only_a_translation_model_needs_a_general_one() {
        let e = env();
        install_test_translation_model(&e.t.paths, &e.config, "transl");
        let err = explain(&e, None).unwrap_err();
        assert_eq!(err.code(), "model_needed");
        assert!(
            err.to_string().contains("needs a general language model"),
            "{err}"
        );
        // …while translate works with it.
        assert_eq!(translate(&e, None, Lang::Ru, Lang::En).unwrap().0, "transl");
    }

    #[test]
    fn missing_or_broken_translation_model_falls_back_with_a_note() {
        let e = env();
        install_test_model(&e.t.paths, &e.config, "gen");
        let t = install_test_translation_model(&e.t.paths, &e.config, "transl");
        std::fs::remove_file(t.file_path(&e.t.paths)).unwrap();
        let (id, reason, notes) = translate(&e, None, Lang::Ru, Lang::En).unwrap();
        assert_eq!((id.as_str(), reason), ("gen", ChoiceReason::Active));
        assert_eq!(notes, ["translation model 'transl' is broken; using 'gen'"]);

        let mut s = settings(&e);
        s.translate.model = Some("ghost".into());
        s.save(&e.config).unwrap();
        let (_, _, notes) = translate(&e, None, Lang::Ru, Lang::En).unwrap();
        assert_eq!(
            notes,
            ["translation model 'ghost' is not installed; using 'gen'"]
        );
    }

    #[test]
    fn a_language_the_translation_model_lacks_uses_the_general_model() {
        let e = env();
        install_test_model(&e.t.paths, &e.config, "gen");
        let t = install_test_translation_model(&e.t.paths, &e.config, "transl");
        // The helper's catalog lists zh, en, ru; restrict to en/ru via the installed langs.
        let db = e.t.db();
        let mut cat = ModelCatalog::builtin();
        let mut item = offlinegloss_core::test_util::llm::publish_test_model(
            e.src.path(),
            "http://127.0.0.1:1",
            "transl",
            &t.version,
        );
        item.kind = offlinegloss_core::llm::ModelKind::Translation;
        item.prompt_format = offlinegloss_core::llm::PromptFormat::LangTag;
        item.langs = vec![Lang::En, Lang::Ru];
        cat.models.push(item);
        let pick = |explicit, from, to| {
            registry::choose_translate(
                &db,
                &e.t.paths,
                &settings(&e),
                &cat,
                explicit,
                Some(from),
                Some(to),
            )
        };
        let c = pick(None, Lang::Ru, Lang::En).unwrap();
        assert_eq!(c.model.id, "transl");
        let c = pick(None, Lang::Ru, Lang::Zh).unwrap();
        assert_eq!(c.model.id, "gen");
        assert_eq!(c.notes, ["'transl' does not translate zh; using 'gen'"]);
        let err = pick(Some("transl"), Lang::Zh, Lang::En).unwrap_err();
        assert_eq!(err.code(), "usage");
    }

    #[test]
    fn use_for_roles() {
        let e = env();
        install_test_model(&e.t.paths, &e.config, "gen");
        install_test_model(&e.t.paths, &e.config, "gen2");
        install_test_translation_model(&e.t.paths, &e.config, "transl");
        let db = e.t.db();
        let use_ =
            |id, r| registry::use_model_for(&db, &e.t.paths, &e.config, id, r).map(|(_, r)| r);

        // A general model, default `both`: active and clears translate.model.
        assert_eq!(use_("gen2", None).unwrap(), UseFor::Both);
        let s = settings(&e);
        assert_eq!(
            (s.model.active.as_deref(), s.translate.model.as_deref()),
            (Some("gen2"), None)
        );
        assert_eq!(use_("transl", None).unwrap(), UseFor::Translate);
        assert_eq!(settings(&e).translate.model.as_deref(), Some("transl"));
        assert_eq!(use_("gen", Some(UseFor::Explain)).unwrap(), UseFor::Explain);
        let s = settings(&e);
        assert_eq!(
            (s.model.active.as_deref(), s.translate.model.as_deref()),
            (Some("gen"), Some("transl"))
        );
        assert_eq!(
            use_("gen2", Some(UseFor::Translate)).unwrap(),
            UseFor::Translate
        );
        assert_eq!(settings(&e).translate.model.as_deref(), Some("gen2"));

        for r in [Some(UseFor::Explain), Some(UseFor::Both)] {
            let err = use_("transl", r).unwrap_err();
            assert_eq!(err.code(), "usage");
            assert!(
                err.to_string()
                    .ends_with("transl is a translation-only model; it cannot explain words"),
                "{err}"
            );
        }

        // Removing the translation model clears translate.model.
        registry::use_model_for(&db, &e.t.paths, &e.config, "transl", None).unwrap();
        registry::remove(&db, &e.t.paths, &e.config, "transl").unwrap();
        assert_eq!(settings(&e).translate.model, None);
    }
}

// ------------------------------------------------------------------ 007 US4 (T045, T046)

mod rules {
    use super::*;
    use offlinegloss_core::lang::Lang;
    use offlinegloss_core::llm::registry::ChoiceReason;
    use offlinegloss_core::test_util::llm::{install_test_model, install_test_translation_model};

    fn set_rule(e: &Env, lang: Lang, id: &str) {
        let mut s = Settings::load(&e.config).unwrap();
        s.model.by_language.insert(lang, id.into());
        s.save(&e.config).unwrap();
    }

    fn tr(
        e: &Env,
        explicit: Option<&str>,
        from: Lang,
        to: Lang,
    ) -> (String, ChoiceReason, Vec<String>) {
        let c = registry::choose_translate(
            &e.t.db(),
            &e.t.paths,
            &Settings::load(&e.config).unwrap(),
            &ModelCatalog::builtin(),
            explicit,
            Some(from),
            Some(to),
        )
        .unwrap();
        (c.model.id, c.reason, c.notes)
    }

    fn ex(e: &Env, word: Lang) -> (String, ChoiceReason) {
        let c = registry::choose_explain(
            &e.t.db(),
            &e.t.paths,
            &Settings::load(&e.config).unwrap(),
            None,
            Some(word),
        )
        .unwrap();
        (c.model.id, c.reason)
    }

    #[test]
    fn translate_order_with_language_rules() {
        let e = env();
        install_test_model(&e.t.paths, &e.config, "gen");
        install_test_model(&e.t.paths, &e.config, "qwen");
        install_test_model(&e.t.paths, &e.config, "rus");
        install_test_translation_model(&e.t.paths, &e.config, "transl");
        set_rule(&e, Lang::Zh, "qwen");

        let lang_zh = ChoiceReason::Lang(Lang::Zh);
        assert_eq!(tr(&e, None, Lang::Zh, Lang::Ru).0, "qwen");
        assert_eq!(tr(&e, None, Lang::Ru, Lang::Zh).1, lang_zh);
        assert_eq!(tr(&e, None, Lang::Ru, Lang::En).0, "transl");
        assert_eq!(
            tr(&e, Some("gen"), Lang::Zh, Lang::En).1,
            ChoiceReason::Explicit
        );
        assert_eq!(lang_zh.as_str(), "lang:zh");

        // Two rules: the source language wins.
        set_rule(&e, Lang::Ru, "rus");
        assert_eq!(tr(&e, None, Lang::Ru, Lang::Zh).0, "rus");
        assert_eq!(tr(&e, None, Lang::Zh, Lang::Ru).0, "qwen");
        assert_eq!(
            tr(&e, None, Lang::En, Lang::Ru).1,
            ChoiceReason::Lang(Lang::Ru)
        );

        // No translation model: model.active.
        let mut s = Settings::load(&e.config).unwrap();
        s.translate.model = None;
        s.save(&e.config).unwrap();
        assert_eq!(tr(&e, None, Lang::En, Lang::En).1, ChoiceReason::Active);
    }

    #[test]
    fn broken_rule_model_is_skipped_with_a_note() {
        let e = env();
        install_test_model(&e.t.paths, &e.config, "gen");
        let q = install_test_model(&e.t.paths, &e.config, "qwen");
        set_rule(&e, Lang::Zh, "qwen");
        std::fs::remove_file(q.file_path(&e.t.paths)).unwrap();
        let (id, reason, notes) = tr(&e, None, Lang::Zh, Lang::En);
        assert_eq!((id.as_str(), reason), ("gen", ChoiceReason::Active));
        assert_eq!(notes, ["model for zh 'qwen' is broken; using 'gen'"]);
        set_rule(&e, Lang::Zh, "ghost");
        assert_eq!(
            tr(&e, None, Lang::Zh, Lang::En).2,
            ["model for zh 'ghost' is not installed; using 'gen'"]
        );
    }

    #[test]
    fn explain_uses_a_rule_only_for_general_models() {
        let e = env();
        install_test_model(&e.t.paths, &e.config, "gen");
        install_test_model(&e.t.paths, &e.config, "qwen");
        install_test_translation_model(&e.t.paths, &e.config, "transl");
        set_rule(&e, Lang::Zh, "qwen");
        set_rule(&e, Lang::Ru, "transl");
        assert_eq!(
            ex(&e, Lang::Zh),
            ("qwen".into(), ChoiceReason::Lang(Lang::Zh))
        );
        assert_eq!(ex(&e, Lang::Ru), ("gen".into(), ChoiceReason::Active));
        assert_eq!(ex(&e, Lang::En), ("gen".into(), ChoiceReason::Active));
        // …while translations from Russian use the translation model by the rule.
        assert_eq!(
            tr(&e, None, Lang::Ru, Lang::En).1,
            ChoiceReason::Lang(Lang::Ru)
        );
    }

    #[test]
    fn removing_a_model_removes_its_rules() {
        let e = env();
        install_test_model(&e.t.paths, &e.config, "gen");
        install_test_model(&e.t.paths, &e.config, "qwen");
        set_rule(&e, Lang::Zh, "qwen");
        set_rule(&e, Lang::En, "qwen");
        set_rule(&e, Lang::Ru, "gen");
        let r = registry::remove(&e.t.db(), &e.t.paths, &e.config, "qwen").unwrap();
        assert_eq!(r.model.id, "qwen");
        assert_eq!(r.rules, [Lang::Zh, Lang::En]);
        let s = Settings::load(&e.config).unwrap();
        assert_eq!(s.model.by_language.len(), 1);
        assert_eq!(s.model.by_language[&Lang::Ru], "gen");
    }

    #[test]
    fn set_and_clear_a_rule() {
        let e = env();
        install_test_model(&e.t.paths, &e.config, "qwen");
        let db = e.t.db();
        let m = registry::set_language_rule(&db, &e.t.paths, &e.config, Lang::Zh, Some("qwen"))
            .unwrap();
        assert_eq!(m.unwrap().id, "qwen");
        assert_eq!(
            Settings::load(&e.config).unwrap().model.by_language[&Lang::Zh],
            "qwen"
        );
        assert!(
            registry::set_language_rule(&db, &e.t.paths, &e.config, Lang::Zh, Some("nope"))
                .is_err()
        );
        registry::set_language_rule(&db, &e.t.paths, &e.config, Lang::Zh, None).unwrap();
        assert!(
            Settings::load(&e.config)
                .unwrap()
                .model
                .by_language
                .is_empty()
        );
    }
}
