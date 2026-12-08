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
