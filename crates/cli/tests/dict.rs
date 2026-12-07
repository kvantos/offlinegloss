//! T036: CLI `dict` commands (contracts/cli.md "Dictionaries") against an
//! in-process HTTP server on 127.0.0.1. No internet.

use std::path::PathBuf;

use assert_cmd::Command;
use axum::Router;
use offlinegloss_core::test_util::{TestData, catalog_json, publish_fixture};
use serde_json::Value;
use tower_http::services::ServeDir;

/// Test data dir + a server publishing `cat-a` v1 and `cat-b` v1.
struct Env {
    t: TestData,
    base: String,
    site: PathBuf,
    _rt: tokio::runtime::Runtime,
}

impl Env {
    fn new() -> Self {
        let t = TestData::new();
        let site = t.dir.path().join("site");
        std::fs::create_dir_all(&site).unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let listener = rt
            .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
            .unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let app = Router::new().fallback_service(ServeDir::new(site.clone()));
        rt.spawn(async move { axum::serve(listener, app).await.unwrap() });
        let env = Env {
            t,
            base,
            site,
            _rt: rt,
        };
        env.publish(&[("cat-a", "1"), ("cat-b", "1")]);
        std::fs::write(
            env.t.dir.path().join("config.toml"),
            format!("catalog_url = \"{}/catalog.json\"\n", env.base),
        )
        .unwrap();
        env
    }

    fn publish(&self, items: &[(&str, &str)]) {
        let items: Vec<_> = items
            .iter()
            .map(|(id, v)| publish_fixture(&self.site, &self.base, id, v))
            .collect();
        std::fs::write(self.site.join("catalog.json"), catalog_json(&items)).unwrap();
    }

    fn run(&self, args: &[&str]) -> (i32, String, String) {
        let o = Command::cargo_bin("offlinegloss")
            .unwrap()
            .arg("--data-dir")
            .arg(self.t.paths.data_dir())
            .args(["--color", "never"])
            .env("OFFLINEGLOSS_CONFIG", self.t.dir.path().join("config.toml"))
            .env_remove("OFFLINEGLOSS_DATA_DIR")
            .args(args)
            .output()
            .unwrap();
        (
            o.status.code().unwrap(),
            String::from_utf8(o.stdout).unwrap(),
            String::from_utf8(o.stderr).unwrap(),
        )
    }

    fn json(&self, args: &[&str]) -> (i32, Value) {
        let mut a = vec!["--json"];
        a.extend_from_slice(args);
        let (code, out, err) = self.run(&a);
        let v = serde_json::from_str(&out).unwrap_or_else(|e| panic!("{e}: {out} / {err}"));
        (code, v)
    }
}

fn ids(v: &Value) -> Vec<String> {
    v["dictionaries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["id"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn catalog_install_list_lookup() {
    let e = Env::new();
    let (code, v) = e.json(&["dict", "catalog"]);
    assert_eq!(code, 0);
    assert_eq!(v["offline"], false);
    assert_eq!(v["dictionaries"][0]["status"], "not_installed");

    let (code, v) = e.json(&["dict", "install", "cat-a"]);
    assert_eq!(code, 0, "{v}");
    assert_eq!(v["installed"][0]["id"], "cat-a");
    assert_eq!(v["failed"], serde_json::json!([]));

    let (_, v) = e.json(&["dict", "catalog"]);
    assert_eq!(v["dictionaries"][0]["status"], "installed");

    let (_, v) = e.json(&["dict", "list"]);
    assert_eq!(ids(&v), ["cat-a"]);
    let (code, out, _) = e.run(&["lookup", "图书馆"]);
    assert_eq!(code, 0);
    assert!(out.contains("library"));
}

#[test]
fn human_catalog_and_install_output() {
    let e = Env::new();
    let (code, out, _) = e.run(&["dict", "catalog"]);
    assert_eq!(code, 0);
    assert!(
        out.contains("cat-a") && out.contains("zh→en") && out.contains("not installed"),
        "{out}"
    );
    let (code, _, err) = e.run(&["dict", "install", "cat-a"]);
    assert_eq!(code, 0, "{err}");
    assert!(err.contains("Installed cat-a 1"), "{err}");
    let (code, _, err) = e.run(&["dict", "install", "cat-a"]);
    assert_eq!(code, 0);
    assert!(err.contains("already installed"), "{err}");
}

#[test]
fn offline_catalog_uses_cache() {
    let e = Env::new();
    e.json(&["dict", "catalog"]);
    std::fs::write(
        e.t.dir.path().join("config.toml"),
        "catalog_url = \"http://127.0.0.1:1/catalog.json\"\n",
    )
    .unwrap();
    // Cache came from another URL, so a fetch is attempted, fails, and the cache is used.
    let (code, v) = e.json(&["dict", "catalog"]);
    assert_eq!(code, 0);
    assert_eq!(v["offline"], true);
    assert_eq!(ids(&v), ["cat-a", "cat-b"]);
}

#[test]
fn offline_without_cache_exits_3() {
    let e = Env::new();
    std::fs::write(
        e.t.dir.path().join("config.toml"),
        "catalog_url = \"http://127.0.0.1:1/catalog.json\"\n",
    )
    .unwrap();
    let (code, v) = e.json(&["dict", "catalog"]);
    assert_eq!(code, 3);
    assert_eq!(v["error"]["code"], "network");
}

#[test]
fn unknown_id_and_partial_failure() {
    let e = Env::new();
    let (code, v) = e.json(&["dict", "install", "cat-a", "nope"]);
    assert_eq!(code, 1, "{v}");
    assert_eq!(v["installed"][0]["id"], "cat-a");
    assert_eq!(v["failed"][0]["id"], "nope");
    assert_eq!(v["failed"][0]["error"]["code"], "not_found");
}

#[test]
fn checksum_mismatch_exits_4() {
    let e = Env::new();
    // Replace the published file after the catalog was written.
    std::fs::write(e.site.join("cat-a-1.ogdict.zst"), b"tampered").unwrap();
    let (code, v) = e.json(&["dict", "install", "cat-a"]);
    assert_eq!(code, 4);
    assert_eq!(v["failed"][0]["error"]["code"], "integrity");
    let (_, v) = e.json(&["dict", "list"]);
    assert_eq!(ids(&v), Vec::<String>::new());
}

#[test]
fn update_keeps_order_and_enabled() {
    let e = Env::new();
    e.json(&["dict", "install", "cat-a", "cat-b"]);
    e.json(&["dict", "disable", "cat-a"]);
    e.publish(&[("cat-a", "2"), ("cat-b", "1")]);
    let (_, v) = e.json(&["dict", "catalog", "--refresh"]);
    assert_eq!(v["dictionaries"][0]["status"], "update_available");
    let (code, v) = e.json(&["dict", "update"]);
    assert_eq!(code, 0, "{v}");
    assert_eq!(v["installed"][0]["id"], "cat-a");
    assert_eq!(v["up_to_date"][0]["id"], "cat-b");
    let (_, v) = e.json(&["dict", "list"]);
    let a = &v["dictionaries"][0];
    assert_eq!(
        (
            a["id"].as_str(),
            a["version"].as_str(),
            a["enabled"].as_bool()
        ),
        (Some("cat-a"), Some("2"), Some(false))
    );
}

#[test]
fn manage_enable_move_info_remove() {
    let e = Env::new();
    e.json(&["dict", "install", "cat-a", "cat-b"]);
    let (code, v) = e.json(&["dict", "move", "cat-b", "--to", "0"]);
    assert_eq!(code, 0);
    assert_eq!(v["position"], 0);
    let (_, v) = e.json(&["dict", "list"]);
    assert_eq!(ids(&v), ["cat-b", "cat-a"]);

    let (_, v) = e.json(&["dict", "disable", "cat-b"]);
    assert_eq!(v["enabled"], false);

    let (code, v) = e.json(&["dict", "info", "cat-a"]);
    assert_eq!(code, 0);
    assert_eq!(v["license"], "CC BY-SA 4.0");
    assert_eq!(v["attribution"], "OfflineGloss test fixture");

    // No TTY and no --yes: refused.
    let (code, _, _) = e.run(&["dict", "remove", "cat-a"]);
    assert_eq!(code, 2);
    let (code, v) = e.json(&["dict", "remove", "cat-a", "--yes"]);
    assert_eq!(code, 0);
    assert_eq!(v["removed"], "cat-a");
    let (_, v) = e.json(&["dict", "list"]);
    assert_eq!(ids(&v), ["cat-b"]);
    let (code, v) = e.json(&["dict", "info", "cat-a"]);
    assert_eq!(code, 1);
    assert_eq!(v["error"]["code"], "not_found");
}

#[test]
fn interrupted_download_resumes() {
    let e = Env::new();
    let (_, v) = e.json(&["dict", "catalog"]);
    let size = v["dictionaries"][0]["download_size"].as_u64().unwrap() as usize;
    let full = std::fs::read(e.site.join("cat-a-1.ogdict.zst")).unwrap();
    assert_eq!(full.len(), size);
    let part = e.t.paths.partial_dir().join("cat-a-1.ogdict.zst.part");
    std::fs::write(&part, &full[..size / 2]).unwrap();
    let (_, v) = e.json(&["dict", "catalog"]);
    assert_eq!(v["dictionaries"][0]["status"], "partial");
    let (code, _, err) = e.run(&["dict", "install", "cat-a"]);
    assert_eq!(code, 0, "{err}");
    assert!(err.contains("resumed"), "{err}");
    assert!(!part.exists());
}
