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
    // 007: LANGS and FOR moved to --json only (contracts/cli.md `model catalog`).
    for col in ["ID", "NAME", "SIZE", "MEMORY", "LICENSE", "STATUS"] {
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
    // 007: KIND added, ACTIVE became ROLE (contracts/cli.md `model list`).
    for col in [
        "ID", "NAME", "KIND", "SIZE", "MEMORY", "ORIGIN", "STATUS", "ROLE",
    ] {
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
    assert!(out.contains("Explanation model: small"), "{out}");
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

// ------------------------------------------------------------------ 007 Story 1 (T014–T016)

mod story1_007 {
    use super::*;
    use offlinegloss_core::llm::catalog::{CatalogModel, SpeedRef};
    use offlinegloss_core::llm::{ModelKind, PromptFormat};
    use offlinegloss_core::test_util::llm::model_catalog_v2_json;

    const GIB16: &str = "17179869184";
    const GIB8: &str = "8589934592";

    fn with_mem(e: &mut Env, total: &str) {
        e.extra_env
            .push(("OFFLINEGLOSS_DEBUG_TOTAL_MEM".into(), total.into()));
    }

    fn line<'a>(out: &'a str, id: &str) -> &'a str {
        out.lines()
            .find(|l| l.split_whitespace().any(|w| w == id))
            .unwrap_or_else(|| panic!("no row for {id}: {out}"))
    }

    #[test]
    fn builtin_catalog_shows_tier_suitability_and_speed() {
        let mut e = Env::new();
        with_mem(&mut e, GIB16);
        e.extra_env
            .push(("OFFLINEGLOSS_DEBUG_MACHINE_CLASS".into(), "cpu".into()));
        let (code, out, _) = e.run(&["model", "catalog"]);
        assert_eq!(code, 0);
        let header = out.lines().next().unwrap();
        for col in [
            "ID",
            "NAME",
            "KIND",
            "SIZE",
            "MEMORY",
            "TIER",
            "SPEED HERE",
            "LICENSE",
            "STATUS",
        ] {
            assert!(header.contains(col), "{header}");
        }
        assert!(line(&out, "gemma-4-e2b-q4km").starts_with("★ "), "{out}");
        assert!(line(&out, "qwen3.5-4b-q4km").starts_with("· "), "{out}");
        assert!(line(&out, "qwen3.5-2b-q4km").starts_with("· "), "{out}");
        assert!(
            line(&out, "gemma-4-e2b-q4km").contains("fast (~8.1 words/s)"),
            "{out}"
        );
        assert!(
            line(&out, "qwen3.5-4b-q4km").contains("usable (~4.5 words/s)"),
            "{out}"
        );
        assert!(!out.contains("(est.)"), "CPU figures are measured: {out}");
        // General models by tier: the 8 GB one first.
        let pos = |id| out.find(id).unwrap();
        assert!(pos("qwen3.5-2b-q4km") < pos("gemma-4-e2b-q4km"), "{out}");

        let (code, v) = e.json(&["model", "catalog"]);
        assert_eq!(code, 0);
        let models = v["models"].as_array().unwrap();
        let get = |id: &str| models.iter().find(|m| m["id"] == id).unwrap();
        let gemma = get("gemma-4-e2b-q4km");
        assert_eq!(gemma["kind"], "general");
        assert_eq!(gemma["prompt_format"], "chat");
        assert_eq!(gemma["tier"], "16GB");
        assert_eq!(gemma["suitable"], true);
        assert_eq!(gemma["recommended"], true);
        assert_eq!(gemma["default"], true);
        assert_eq!(gemma["speed"]["class"], "fast");
        assert_eq!(gemma["speed"]["tokens_per_s"], 10.8);
        assert_eq!(gemma["speed"]["estimated"], false);
        assert_eq!(get("qwen3.5-2b-q4km")["tier"], "8GB");
        assert_eq!(get("qwen3.5-4b-q4km")["recommended"], false);
        assert_eq!(get("qwen3.5-4b-q4km")["note"], "Strong for Chinese.");
        assert!(gemma["note"].is_null());
        for m in models {
            assert!(
                !m["license"].as_str().unwrap().is_empty()
                    && !m["attribution"].as_str().unwrap().is_empty(),
                "FR-007: {m}"
            );
        }
    }

    #[test]
    fn eight_gb_machine_moves_the_star_to_the_small_model() {
        let mut e = Env::new();
        with_mem(&mut e, GIB8);
        let (_, out, _) = e.run(&["model", "catalog"]);
        assert!(line(&out, "qwen3.5-2b-q4km").starts_with("★ "), "{out}");
        assert!(line(&out, "gemma-4-e2b-q4km").starts_with("  "), "{out}");
        assert!(line(&out, "qwen3.5-4b-q4km").starts_with("  "), "{out}");
        let (_, v) = e.json(&["model", "catalog"]);
        for m in v["models"].as_array().unwrap() {
            let small = m["id"] == "qwen3.5-2b-q4km";
            // MADLAD (8 GB tier) fits too, but a translation model is never ★.
            let fits = small || m["id"] == "madlad400-3b-q4km";
            assert_eq!(m["suitable"], fits, "{m}");
            assert_eq!(m["recommended"], small, "{m}");
        }
    }

    /// A v2 catalog: translation first in catalog order, a model too big for 16 GB, a
    /// fast one with an estimated Apple figure, and a slow one with a note.
    fn v2_site() -> Site {
        let s = site();
        let mut trans = publish_test_model(&s.dir, &s.base, "trans", "1");
        trans.kind = ModelKind::Translation;
        trans.prompt_format = PromptFormat::LangTag;
        trans.speed = Some(SpeedRef {
            cpu: Some(9.0),
            ..Default::default()
        });
        let mut big = publish_test_model(&s.dir, &s.base, "big", "1");
        big.mem_required = 20_000_000_000;
        let mut tiny = publish_test_model(&s.dir, &s.base, "tiny", "1");
        tiny.speed = Some(SpeedRef {
            cpu: Some(12.0),
            apple: Some(24.0),
            apple_estimated: true,
        });
        let mut slowm = publish_test_model(&s.dir, &s.base, "slowm", "1");
        slowm.speed = Some(SpeedRef {
            cpu: Some(2.0),
            ..Default::default()
        });
        slowm.note = Some("Slow but careful.".into());
        let models: Vec<CatalogModel> = vec![trans, big, tiny, slowm];
        std::fs::write(s.dir.join("models-v2.json"), model_catalog_v2_json(&models)).unwrap();
        s.e.config(&format!(
            "[model]\ncatalog_url = \"{}/models-v2.json\"\n",
            s.base
        ));
        s
    }

    #[test]
    fn fetched_v2_catalog_orders_rows_and_marks_estimates() {
        let mut s = v2_site();
        with_mem(&mut s.e, GIB16);
        s.e.extra_env
            .push(("OFFLINEGLOSS_DEBUG_MACHINE_CLASS".into(), "apple".into()));
        let (code, _, err) = s.e.run(&["model", "catalog", "--refresh"]);
        assert_eq!(code, 0, "{err}");
        let (_, out, _) = s.e.run(&["model", "catalog"]);
        let order: Vec<&str> = ["tiny", "slowm", "big", "trans"]
            .into_iter()
            .map(|id| line(&out, id))
            .collect();
        let pos: Vec<usize> = order.iter().map(|l| out.find(l).unwrap()).collect();
        assert!(pos.windows(2).all(|w| w[0] < w[1]), "{out}");
        assert!(line(&out, "tiny").starts_with("★ "), "{out}");
        assert!(
            line(&out, "tiny").contains("fast (~18 words/s) (est.)"),
            "{out}"
        );
        assert!(line(&out, "slowm").starts_with("· "), "{out}");
        assert!(
            line(&out, "slowm").contains(" – "),
            "no Apple figure: {out}"
        );
        assert!(line(&out, "big").starts_with("  "), "{out}");
        assert!(line(&out, "big").contains(">16 GB"), "{out}");
        assert!(line(&out, "trans").contains("translate"), "{out}");

        let (_, v) = s.e.json(&["model", "catalog"]);
        let m = |id: &str| {
            v["models"]
                .as_array()
                .unwrap()
                .iter()
                .find(|m| m["id"] == id)
                .unwrap()
                .clone()
        };
        assert_eq!(m("trans")["kind"], "translation");
        assert_eq!(m("trans")["prompt_format"], "lang_tag");
        assert_eq!(m("trans")["recommended"], false);
        assert_eq!(m("tiny")["speed"]["estimated"], true);
        assert_eq!(m("tiny")["speed"]["tokens_per_s"], 24.0);
        assert_eq!(m("big")["tier"], ">16GB");
        assert_eq!(m("big")["suitable"], false);
        assert!(m("slowm")["speed"].is_null());
        assert_eq!(m("slowm")["note"], "Slow but careful.");
    }

    #[test]
    fn install_of_a_slow_model_says_so_first() {
        let mut s = v2_site();
        // The speed figures are for CPU machines; macOS runners count as Apple.
        s.e.extra_env
            .push(("OFFLINEGLOSS_DEBUG_MACHINE_CLASS".into(), "cpu".into()));
        s.e.run(&["model", "catalog", "--refresh"]);
        let (code, _, err) = s.e.run(&["model", "install", "slowm"]);
        assert_eq!(code, 0, "{err}");
        let slow = err
            .find("note: slowm is slow on this machine (about 1.5 words per second; ")
            .unwrap_or_else(|| panic!("{err}"));
        let note = err
            .find("note: Slow but careful.")
            .unwrap_or_else(|| panic!("{err}"));
        let done = err.find("Installed slowm 1.").unwrap();
        assert!(slow < done && note < done, "{err}");
        // A fast model: no slow-note.
        let (code, _, err) = s.e.run(&["model", "install", "tiny"]);
        assert_eq!(code, 0, "{err}");
        assert!(!err.contains("is slow"), "{err}");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn slow_install_asks_on_a_terminal() {
        let mut s = v2_site();
        // The speed figures are for CPU machines; macOS runners count as Apple.
        s.e.extra_env
            .push(("OFFLINEGLOSS_DEBUG_MACHINE_CLASS".into(), "cpu".into()));
        s.e.run(&["model", "catalog", "--refresh"]);
        let (code, out) = s.e.run_tty(&["model", "install", "slowm"], "n\n");
        assert_eq!(code, 130, "{out}");
        assert!(out.contains("Continue? [y/N]"), "{out}");
        let (_, v) = s.e.json(&["model", "list"]);
        assert!(v.as_array().unwrap().is_empty(), "nothing installed: {v}");
        let partial = s.e.t.paths.models_partial_dir();
        assert!(
            std::fs::read_dir(&partial).map_or(true, |d| d.count() == 0),
            "nothing downloaded"
        );

        let (code, out) = s.e.run_tty(&["model", "install", "slowm", "--yes"], "");
        assert_eq!(code, 0, "{out}");
        assert!(!out.contains("Continue?"), "{out}");
        assert!(out.contains("is slow on this machine"), "{out}");
    }

    #[test]
    fn model_removed_from_the_catalog_keeps_working() {
        let s = site();
        let e = &s.e;
        e.run(&["model", "catalog", "--refresh"]);
        let (code, _, err) = e.run(&["model", "install", "tiny"]);
        assert_eq!(code, 0, "{err}");
        s.publish(&[("small", "1")]);
        let (code, _, err) = e.run(&["model", "catalog", "--refresh"]);
        assert_eq!(code, 0, "{err}");

        let (_, out, _) = e.run(&["model", "catalog"]);
        assert!(line(&out, "tiny").contains("no longer offered"), "{out}");
        let (_, v) = e.json(&["model", "catalog"]);
        let tiny = v["models"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["id"] == "tiny")
            .unwrap()
            .clone();
        assert_eq!(tiny["status"], "no_longer_offered");

        let (_, out, _) = e.run(&["model", "list"]);
        assert!(line(&out, "tiny").contains("no longer offered"), "{out}");
        let (_, v) = e.json(&["model", "list"]);
        assert_eq!(v[0]["id"], "tiny");
        assert_eq!(v[0]["status"], "ready");
        assert_eq!(v[0]["offered"], false);

        e.set_script(&offlinegloss_core::test_util::llm::Script {
            fallback: Some(offlinegloss_core::test_util::llm::ScriptedTurn::text(&[
                "ok",
            ])),
            ..Default::default()
        });
        let (code, out, err) = e.run(&["translate", "--to", "en", "Я читаю."]);
        assert_eq!(code, 0, "{err}");
        assert_eq!(out.trim(), "ok");
    }
}

// ------------------------------------------------------------------ 007 Story 2 (T030, T032)

mod story2_007 {
    use super::*;

    fn roles(e: &Env, id: &str) -> Vec<String> {
        let (_, v) = e.json(&["model", "list"]);
        v.as_array()
            .unwrap()
            .iter()
            .find(|m| m["id"] == id)
            .unwrap_or_else(|| panic!("{id} not listed: {v}"))["roles"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r.as_str().unwrap().to_owned())
            .collect()
    }

    #[test]
    fn use_sets_roles_and_list_shows_them() {
        let e = Env::new();
        e.model("gen").model("gen2").translation_model("transl");
        assert_eq!(roles(&e, "gen"), ["explain"]);
        assert_eq!(roles(&e, "transl"), ["translate"]);
        assert!(roles(&e, "gen2").is_empty());

        let (code, out, err) = e.run(&["model", "use", "gen2"]);
        assert_eq!(code, 0, "{err}");
        assert!(
            out.contains("Translation model: gen2 (") && out.contains("Explanation model: gen2 ("),
            "{out}"
        );
        assert_eq!(roles(&e, "gen2"), ["explain", "translate"]);
        assert!(roles(&e, "transl").is_empty(), "translate.model cleared");

        let (code, out, _) = e.run(&["model", "use", "transl"]);
        assert_eq!(code, 0);
        assert!(out.contains("Translation model: transl ("), "{out}");
        assert!(!out.contains("Explanation model"), "{out}");
        let (code, out, _) = e.run(&["model", "use", "gen", "--for", "explain"]);
        assert_eq!(code, 0);
        assert!(out.contains("Explanation model: gen ("), "{out}");
        assert_eq!(roles(&e, "gen"), ["explain"]);
        assert_eq!(roles(&e, "transl"), ["translate"]);
        let (code, _, _) = e.run(&["model", "use", "gen2", "--for", "translate"]);
        assert_eq!(code, 0);
        assert_eq!(roles(&e, "gen2"), ["translate"]);

        for f in ["explain", "both"] {
            let (code, _, err) = e.run(&["model", "use", "transl", "--for", f]);
            assert_eq!(code, 2, "{err}");
            assert!(
                err.contains("transl is a translation-only model; it cannot explain words"),
                "{err}"
            );
        }

        let (_, out, _) = e.run(&["model", "list"]);
        let header = out.lines().next().unwrap();
        assert!(
            header.contains("KIND") && header.contains("ROLE"),
            "{header}"
        );
        assert!(!header.contains("ACTIVE"), "{header}");
        let row = out.lines().find(|l| l.starts_with("transl ")).unwrap();
        assert!(row.contains("translate"), "{row}");
        let (_, v) = e.json(&["model", "list"]);
        let t = v
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["id"] == "transl")
            .unwrap();
        assert_eq!(t["kind"], "translation");
        assert_eq!(t["prompt_format"], "lang_tag");
        assert_eq!(t["active"], false);
    }

    #[test]
    fn use_prints_the_catalog_note() {
        let s = site();
        let mut m = publish_test_model(&s.dir, &s.base, "noted", "1");
        m.note = Some("Good as a backup.".into());
        std::fs::write(
            s.dir.join("models-v2.json"),
            offlinegloss_core::test_util::llm::model_catalog_v2_json(&[m]),
        )
        .unwrap();
        s.e.config(&format!(
            "[model]\ncatalog_url = \"{}/models-v2.json\"\n",
            s.base
        ));
        s.e.run(&["model", "catalog", "--refresh"]);
        let (code, _, err) = s.e.run(&["model", "install", "noted"]);
        assert_eq!(code, 0, "{err}");
        let (code, _, err) = s.e.run(&["model", "use", "noted"]);
        assert_eq!(code, 0, "{err}");
        assert!(err.contains("note: Good as a backup."), "{err}");
    }

    #[test]
    fn import_of_a_translation_only_gguf() {
        let e = Env::new();
        let file = e.t.dir.path().join("madlad.gguf");
        offlinegloss_core::test_util::llm::TestGguf::madlad("Test MADLAD").write(&file);
        let (code, out, err) = e.run(&["model", "import", file.to_str().unwrap()]);
        assert_eq!(code, 0, "{err}");
        assert!(
            out.starts_with("Imported file-madlad (translation-only, "),
            "{out}"
        );
        assert!(
            out.contains("file-madlad is now the translation model."),
            "{out}"
        );
        let (_, v) = e.json(&["model", "list"]);
        assert_eq!(v[0]["kind"], "translation");
        assert_eq!(v[0]["roles"][0], "translate");
        let (code, v) = e.json(&["config", "get", "model.active"]);
        assert_eq!(code, 0);
        assert!(v["value"].is_null(), "{v}");
    }
}

// ------------------------------------------------------------------ 007 Story 4 (T047)

mod story4_007 {
    use super::*;

    #[test]
    fn language_rules_with_model_use() {
        let e = Env::new();
        e.model("gen").model("qwen").translation_model("transl");
        let (code, out, err) = e.run(&["model", "use", "qwen", "--lang", "zh"]);
        assert_eq!(code, 0, "{err}");
        assert!(out.contains("Model for zh: qwen ("), "{out}");
        assert!(!err.contains("keep using"), "{err}");

        let (code, out, err) = e.run(&["model", "use", "transl", "--lang", "ru"]);
        assert_eq!(code, 0, "{err}");
        assert!(out.contains("Model for ru: transl ("), "{out}");
        assert!(
            err.contains("note: explanations of ru words keep using 'gen'"),
            "{err}"
        );

        let (_, out, _) = e.run(&["model", "list"]);
        let row = out.lines().find(|l| l.starts_with("qwen ")).unwrap();
        assert!(row.trim_end().ends_with("zh"), "{row}");
        let (_, v) = e.json(&["model", "list"]);
        let roles = |id: &str| {
            v.as_array()
                .unwrap()
                .iter()
                .find(|m| m["id"] == id)
                .unwrap()["roles"]
                .clone()
        };
        assert_eq!(roles("qwen"), serde_json::json!(["lang:zh"]));
        assert_eq!(roles("transl"), serde_json::json!(["translate", "lang:ru"]));

        let (code, _, err) = e.run(&["model", "use", "qwen", "--lang", "zh", "--for", "explain"]);
        assert_eq!(code, 2, "{err}");
        let (code, _, err) = e.run(&["model", "use", "nope", "--lang", "zh"]);
        assert_eq!(code, 1, "{err}");

        let (code, out, err) = e.run(&["model", "use", "--lang", "ru", "--clear"]);
        assert_eq!(code, 0, "{err}");
        assert!(out.contains("Rule for ru removed."), "{out}");
        assert_eq!(roles_after(&e, "transl"), serde_json::json!(["translate"]));

        let (code, out, err) = e.run(&["model", "remove", "qwen", "--yes"]);
        assert_eq!(code, 0, "{err}");
        assert!(out.contains("Removed qwen."), "{out}");
        assert!(out.contains("Rule for zh removed."), "{out}");
        let (_, v) = e.json(&["config", "get", "model.by_language.zh"]);
        assert!(v["value"].is_null(), "{v}");
    }

    fn roles_after(e: &Env, id: &str) -> serde_json::Value {
        let (_, v) = e.json(&["model", "list"]);
        v.as_array()
            .unwrap()
            .iter()
            .find(|m| m["id"] == id)
            .unwrap()["roles"]
            .clone()
    }
}
