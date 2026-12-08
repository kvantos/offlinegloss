//! 002 T028: `model catalog | install | list | use` against an in-process HTTP server on
//! 127.0.0.1 (contracts/cli.md `model`). No internet.

mod common;

use axum::Router;
use common::Env;
use offlinegloss_core::test_util::llm::{model_catalog_json, publish_test_model};
use tower_http::services::ServeDir;

/// Env + a server publishing models `tiny` and `small`, and config pointing at it.
struct Site {
    e: Env,
    base: String,
    dir: std::path::PathBuf,
    _rt: tokio::runtime::Runtime,
}

fn site() -> Site {
    let e = Env::new();
    let dir = e.t.dir.path().join("site");
    std::fs::create_dir_all(&dir).unwrap();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let listener = rt
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let app = Router::new().fallback_service(ServeDir::new(dir.clone()));
    rt.spawn(async move { axum::serve(listener, app).await.unwrap() });
    let s = Site {
        e,
        base,
        dir,
        _rt: rt,
    };
    s.publish(&[("tiny", "1"), ("small", "1")]);
    s.e.config(&format!(
        "[model]\ncatalog_url = \"{}/models.json\"\n",
        s.base
    ));
    s
}

impl Site {
    fn publish(&self, items: &[(&str, &str)]) {
        let models: Vec<_> = items
            .iter()
            .map(|(id, v)| publish_test_model(&self.dir, &self.base, id, v))
            .collect();
        std::fs::write(self.dir.join("models.json"), model_catalog_json(&models)).unwrap();
    }
}

#[test]
fn builtin_catalog_works_offline_and_marks_recommendations() {
    let e = Env::new();
    let (code, out, _) = e.run(&["model", "catalog"]);
    assert_eq!(code, 0);
    let header = out.lines().next().unwrap();
    for col in [
        "ID", "NAME", "SIZE", "MEMORY", "LANGS", "FOR", "LICENSE", "STATUS",
    ] {
        assert!(header.contains(col), "{header}");
    }
    assert!(out.contains("gemma-4-e2b-q4km") && out.contains("Apache-2.0"));
    let (code, v) = e.json(&["model", "catalog"]);
    assert_eq!(code, 0);
    assert_eq!(v["source"], "builtin");
    let m = &v["models"][0];
    for k in [
        "id",
        "name",
        "file_size",
        "mem_required",
        "langs",
        "recommended",
        "license",
        "status",
    ] {
        assert!(!m[k].is_null(), "{k}");
    }
    assert_eq!(m["status"], "not_installed");
}

#[test]
fn refresh_install_list_use() {
    let s = site();
    let e = &s.e;
    let (code, v) = e.json(&["model", "catalog", "--refresh"]);
    assert_eq!(code, 0, "{v}");
    assert_eq!(v["source"], "fetched");
    let ids: Vec<_> = v["models"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].clone())
        .collect();
    assert_eq!(ids, ["tiny", "small"]);
    // Recommended on a desktop (mem_required 200 MB) → ★
    let (_, out, _) = e.run(&["model", "catalog"]);
    assert!(out.contains("★ tiny"), "{out}");

    let (code, out, err) = e.run(&["model", "install", "tiny"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.is_empty());
    assert!(
        err.contains("Installed tiny 1.") && err.contains("tiny is now the active model"),
        "{err}"
    );
    let (code, v) = e.json(&["model", "install", "small", "tiny"]);
    assert_eq!(code, 0);
    assert_eq!(v["installed"][0]["id"], "small");
    assert_eq!(v["installed"][0]["active"], false);
    assert_eq!(v["up_to_date"][0]["id"], "tiny");

    let (code, out, _) = e.run(&["model", "list"]);
    assert_eq!(code, 0);
    let header = out.lines().next().unwrap();
    for col in ["ID", "NAME", "SIZE", "MEMORY", "ORIGIN", "STATUS", "ACTIVE"] {
        assert!(header.contains(col), "{header}");
    }
    let (_, v) = e.json(&["model", "list"]);
    let list = v.as_array().unwrap();
    assert_eq!(list.len(), 2);
    let tiny = list.iter().find(|m| m["id"] == "tiny").unwrap();
    assert_eq!(tiny["active"], true);
    assert_eq!(tiny["origin"], "catalog");
    assert_eq!(tiny["status"], "ready");
    assert_eq!(tiny["mem_required"], 200_000_000);
    for k in ["name", "path", "file_size"] {
        assert!(!tiny[k].is_null(), "{k}");
    }

    let (code, out, _) = e.run(&["model", "use", "small"]);
    assert_eq!(code, 0);
    assert!(out.contains("Active model: small"));
    let (code, _, _) = e.run(&["model", "use", "nope"]);
    assert_eq!(code, 1);
    let (code, v) = e.json(&["model", "install", "nope"]);
    assert_eq!(code, 1);
    assert_eq!(v["failed"][0]["error"]["code"], "not_found");

    // A newer version in the catalog shows as an update.
    s.publish(&[("tiny", "2"), ("small", "1")]);
    let (_, v) = e.json(&["model", "catalog", "--refresh"]);
    assert_eq!(v["models"][0]["status"], "update_available");
    let (_, v) = e.json(&["model", "list"]);
    assert!(
        v.as_array()
            .unwrap()
            .iter()
            .any(|m| m["status"] == "update_available")
    );
    let (code, _, err) = e.run(&["model", "install", "tiny"]);
    assert_eq!(code, 0, "{err}");
    let (_, v) = e.json(&["model", "list"]);
    assert!(v.as_array().unwrap().iter().all(|m| m["status"] == "ready"));
}

#[test]
fn corrupt_download_is_rejected() {
    let s = site();
    // Replace the published file after the catalog was written: checksum mismatch.
    std::fs::write(s.dir.join("tiny-1.gguf"), b"not the model").unwrap();
    s.e.run(&["model", "catalog", "--refresh"]);
    let (code, v) = s.e.json(&["model", "install", "tiny"]);
    assert_eq!(code, 4, "{v}");
    assert_eq!(v["failed"][0]["error"]["code"], "integrity");
    let (_, v) = s.e.json(&["model", "list"]);
    assert_eq!(v.as_array().unwrap().len(), 0);
}

#[test]
fn offline_refresh_falls_back_with_a_note() {
    let e = Env::new();
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    drop(l);
    e.config(&format!(
        "[model]\ncatalog_url = \"http://127.0.0.1:{port}/models.json\"\n"
    ));
    let (code, out, err) = e.run(&["model", "catalog", "--refresh"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("gemma-4-e2b-q4km"));
    assert!(err.contains("Offline"), "{err}");
}

// ------------------------------------------------------------------ Story 3 (T056)

mod story3 {
    use super::*;
    use offlinegloss_core::llm::catalog::{ModelCatalog, save_cache};
    use offlinegloss_core::test_util::llm::{Script, ScriptedLoad, ScriptedTurn, TestGguf};
    use std::time::{Duration, Instant};

    #[test]
    fn import_list_info_remove() {
        let e = Env::new();
        let file = e.t.dir.path().join("Some Model.gguf");
        TestGguf::qwen35("Tiny Qwen").write(&file);
        let bytes = std::fs::read(&file).unwrap();

        let (code, out, err) = e.run(&["model", "import", file.to_str().unwrap()]);
        assert_eq!(code, 0, "{err}");
        assert!(out.contains("Imported file-some-model (Tiny Qwen"), "{out}");
        assert!(out.contains("file-some-model is now the active model"));
        assert_eq!(std::fs::read(&file).unwrap(), bytes, "file untouched");

        let (code, _, err) = e.run(&["model", "import", file.to_str().unwrap()]);
        assert_eq!(code, 5, "conflict: {err}");
        let (code, v) = e.json(&[
            "model",
            "import",
            file.to_str().unwrap(),
            "--id",
            "mine",
            "--name",
            "Mine",
        ]);
        assert_eq!(code, 0);
        assert_eq!(
            (v["id"].as_str(), v["name"].as_str()),
            (Some("mine"), Some("Mine"))
        );
        assert_eq!(v["active"], false);
        let (code, _, _) = e.run(&[
            "model",
            "import",
            file.to_str().unwrap(),
            "--id",
            "mine",
            "--replace",
        ]);
        assert_eq!(code, 0);

        let (_, v) = e.json(&["model", "list"]);
        let rows = v.as_array().unwrap();
        assert_eq!(rows.len(), 2);
        assert!(
            rows.iter()
                .all(|m| m["origin"] == "file" && m["status"] == "ready")
        );

        let (code, out, _) = e.run(&["model", "info", "file-some-model"]);
        assert_eq!(code, 0);
        for k in [
            "Origin",
            "file",
            "Memory needed",
            "Memory available",
            "Active",
            "yes",
        ] {
            assert!(out.contains(k), "{k}: {out}");
        }
        let (_, v) = e.json(&["model", "info", "file-some-model"]);
        assert!(v["mem_required"].as_u64().unwrap() > 512 << 20);
        assert!(v["available_memory"].is_u64());
        assert_eq!(v["installed"]["origin"], "file");
        let (code, v) = e.json(&["model", "info", "gemma-4-e2b-q4km"]);
        assert_eq!(code, 0, "catalog-only models have info too");
        assert_eq!(v["status"], "not_installed");
        assert_eq!(e.run(&["model", "info", "nope"]).0, 1);

        // Remove: without a TTY it needs --yes (exit 2).
        let (code, _, err) = e.run(&["model", "remove", "file-some-model"]);
        assert_eq!(code, 2, "{err}");
        assert!(err.contains("--yes"));
        let (code, out, _) = e.run(&["model", "remove", "file-some-model", "--yes"]);
        assert_eq!(code, 0);
        assert!(out.contains("Removed file-some-model."));
        assert!(file.exists(), "imported file is kept");
        let (code, _, err) = e.run(&["translate", "--to", "en", "Привет"]);
        assert_eq!(code, 6, "active model cleared: {err}");
    }

    #[test]
    fn import_of_a_truncated_file_exits_4() {
        let e = Env::new();
        let file = e.t.dir.path().join("broken.gguf");
        TestGguf::qwen35("Q").write(&file);
        let bytes = std::fs::read(&file).unwrap();
        std::fs::write(&file, &bytes[..bytes.len() - 64]).unwrap();
        let (code, _, err) = e.run(&["model", "import", file.to_str().unwrap()]);
        assert_eq!(code, 4, "{err}");
        assert!(err.contains("truncated"), "{err}");
        let (_, v) = e.json(&["model", "list"]);
        assert_eq!(v.as_array().unwrap().len(), 0);
    }

    /// Env whose active model `tiny` needs 10 GB per the catalog, and a `small` model
    /// (200 MB) is in the catalog too.
    fn big_model_env() -> Env {
        let mut e = Env::with_dicts();
        e.model("tiny");
        let dir = e.t.dir.path().join("pub");
        std::fs::create_dir_all(&dir).unwrap();
        let mut tiny = publish_test_model(&dir, "http://127.0.0.1:1", "tiny", "1");
        tiny.mem_required = 10_000_000_000;
        let small = publish_test_model(&dir, "http://127.0.0.1:1", "small", "1");
        let catalog = ModelCatalog::parse(&model_catalog_json(&[tiny, small])).unwrap();
        save_cache(&e.t.paths, "http://127.0.0.1:1/models.json", &catalog).unwrap();
        e.set_script(&Script::turns(vec![ScriptedTurn::text(&["Hello"])]));
        e.extra_env.push((
            "OFFLINEGLOSS_DEBUG_AVAILABLE_MEM".into(),
            "3000000000".into(),
        ));
        e
    }

    #[test]
    fn low_memory_refuses_with_exit_7_and_force_load_proceeds() {
        let e = big_model_env();
        let (code, out, err) = e.run(&["translate", "--to", "en", "Привет"]);
        assert_eq!(code, 7, "{err}");
        assert!(out.is_empty());
        assert!(err.contains("10.0 GB") && err.contains("3.0 GB"), "{err}");
        assert!(err.contains("'small'"), "smaller model hint: {err}");
        assert!(!err.contains("Loading"), "never attempted: {err}");
        let (code, v) = e.json(&["translate", "--to", "en", "Привет"]);
        assert_eq!(code, 7);
        assert_eq!(v["error"]["code"], "memory");

        let (code, out, err) = e.run(&["translate", "--force-load", "--to", "en", "Привет"]);
        assert_eq!(code, 0, "{err}");
        assert!(
            err.contains("--force-load") && err.contains("10.0 GB"),
            "estimate first: {err}"
        );
        assert_eq!(out, "Hello\n");

        let (code, _, err) = e.run(&["explain", "книгами"]);
        assert_eq!(code, 7, "{err}");
    }

    #[test]
    fn tight_memory_warns_and_loads() {
        let mut e = big_model_env();
        e.extra_env.pop();
        e.extra_env.push((
            "OFFLINEGLOSS_DEBUG_AVAILABLE_MEM".into(),
            "11000000000".into(),
        ));
        let (code, out, err) = e.run(&["translate", "--to", "en", "Привет"]);
        assert_eq!(code, 0, "{err}");
        assert!(err.contains("memory is tight"), "{err}");
        assert_eq!(out, "Hello\n");
    }

    #[test]
    fn broken_active_model_is_a_clear_error() {
        let e = Env::with_dicts();
        e.model("tiny");
        std::fs::remove_file(e.t.paths.models_dir().join("tiny.gguf")).unwrap();
        let (code, _, err) = e.run(&["translate", "--to", "en", "Привет"]);
        assert_eq!(code, 4, "{err}");
        assert!(
            err.contains("model 'tiny' is broken") && err.contains("missing"),
            "{err}"
        );
        let (_, v) = e.json(&["model", "list"]);
        assert_eq!(v[0]["status"], "broken");
        let (code, out, _) = e.run(&["lookup", "книгами"]);
        assert_eq!(code, 0);
        assert!(out.contains("книга"));
    }

    #[cfg(unix)]
    #[test]
    fn ctrl_c_during_load_exits_130_promptly() {
        let e = Env::with_dicts();
        e.model("tiny");
        e.set_script(&Script {
            load: Some(ScriptedLoad {
                steps: 100,
                delay_ms: 100,
            }),
            ..Script::default()
        });
        let child = e.spawn(&["translate", "--to", "en", "Привет"]);
        std::thread::sleep(Duration::from_millis(400));
        common::interrupt(&child);
        let t = Instant::now();
        let (code, out, err) = common::finish(child);
        assert!(
            t.elapsed() < Duration::from_secs(1),
            "took {:?}",
            t.elapsed()
        );
        assert_eq!(code, 130, "{err}");
        assert!(err.contains("Loading tiny"), "progress shown: {err}");
        assert!(out.is_empty());
    }
}
