//! T035: downloads and catalog fetch against an in-process HTTP server.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use axum::Router;
use axum::body::Body;
use axum::extract::{Path as UrlPath, State};
use axum::routing::get;
use offlinegloss_core::CoreError;
use offlinegloss_core::cancel::CancelFlag;
use offlinegloss_core::dict::install::install_from_part;
use offlinegloss_core::dict::registry;
use offlinegloss_core::test_util::{TestData, catalog_json, publish_fixture};
use offlinegloss_remote::catalog_fetch::fetch_catalog;
use offlinegloss_remote::download::download;
use offlinegloss_remote::{RemoteError, client};
use tower_http::services::ServeDir;

/// Serves `dir` at `/files/*` (with Range support) and at `/norange/{name}`
/// (always 200 with the whole file). Returns the base URL.
async fn serve(dir: PathBuf) -> String {
    async fn no_range(State(dir): State<PathBuf>, UrlPath(name): UrlPath<String>) -> Body {
        Body::from(std::fs::read(dir.join(name)).unwrap())
    }
    let app = Router::new()
        .nest_service("/files", ServeDir::new(dir.clone()))
        .route("/norange/{name}", get(no_range))
        .with_state(dir);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr: SocketAddr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}")
}

/// 3 MiB of non-repeating bytes.
fn payload(dir: &Path) -> Vec<u8> {
    let data: Vec<u8> = (0..3u32 << 20)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8)
        .collect();
    std::fs::write(dir.join("big.bin"), &data).unwrap();
    data
}

fn closed_port_url() -> String {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    drop(l);
    format!("http://127.0.0.1:{port}")
}

#[tokio::test]
async fn full_download() {
    let t = TestData::new();
    let data = payload(t.dir.path());
    let base = serve(t.dir.path().to_path_buf()).await;
    let part = t.paths.partial_dir().join("big.part");
    let mut last = None;
    let p = download(
        &client().unwrap(),
        &format!("{base}/files/big.bin"),
        &part,
        |p| last = Some(p),
        &CancelFlag::new(),
    )
    .await
    .unwrap();
    assert_eq!(std::fs::read(&part).unwrap(), data);
    assert_eq!(
        (p.downloaded, p.total, p.resumed),
        (data.len() as u64, Some(data.len() as u64), false)
    );
    assert_eq!(last, Some(p));
}

#[tokio::test]
async fn resumes_with_range() {
    let t = TestData::new();
    let data = payload(t.dir.path());
    let base = serve(t.dir.path().to_path_buf()).await;
    let part = t.paths.partial_dir().join("big.part");
    std::fs::write(&part, &data[..1 << 20]).unwrap();
    let mut first = None;
    let p = download(
        &client().unwrap(),
        &format!("{base}/files/big.bin"),
        &part,
        |p| {
            first.get_or_insert(p);
        },
        &CancelFlag::new(),
    )
    .await
    .unwrap();
    assert!(p.resumed);
    assert_eq!(
        first.unwrap().downloaded,
        1 << 20,
        "continued from the existing bytes"
    );
    assert_eq!(std::fs::read(&part).unwrap(), data);
}

#[tokio::test]
async fn server_ignoring_range_restarts_cleanly() {
    let t = TestData::new();
    let data = payload(t.dir.path());
    let base = serve(t.dir.path().to_path_buf()).await;
    let part = t.paths.partial_dir().join("big.part");
    std::fs::write(&part, vec![0xAA; 1000]).unwrap();
    let p = download(
        &client().unwrap(),
        &format!("{base}/norange/big.bin"),
        &part,
        |_| {},
        &CancelFlag::new(),
    )
    .await
    .unwrap();
    assert!(!p.resumed);
    assert_eq!(std::fs::read(&part).unwrap(), data);
}

#[tokio::test]
async fn already_complete_part_is_accepted() {
    let t = TestData::new();
    let data = payload(t.dir.path());
    let base = serve(t.dir.path().to_path_buf()).await;
    let part = t.paths.partial_dir().join("big.part");
    std::fs::write(&part, &data).unwrap();
    let p = download(
        &client().unwrap(),
        &format!("{base}/files/big.bin"),
        &part,
        |_| {},
        &CancelFlag::new(),
    )
    .await
    .unwrap();
    assert_eq!(p.downloaded, data.len() as u64);
    assert_eq!(std::fs::read(&part).unwrap(), data);
}

#[tokio::test]
async fn cancellation_keeps_part() {
    let t = TestData::new();
    let data = payload(t.dir.path());
    let base = serve(t.dir.path().to_path_buf()).await;
    let part = t.paths.partial_dir().join("big.part");
    let cancel = CancelFlag::new();
    let c2 = cancel.clone();
    let err = download(
        &client().unwrap(),
        &format!("{base}/files/big.bin"),
        &part,
        move |p| {
            if p.downloaded > 0 {
                c2.cancel();
            }
        },
        &cancel,
    )
    .await
    .unwrap_err();
    assert!(matches!(err, RemoteError::Cancelled));
    let kept = std::fs::read(&part).unwrap();
    assert!(
        !kept.is_empty() && kept.len() < data.len(),
        "kept {} bytes",
        kept.len()
    );
    assert_eq!(&data[..kept.len()], &kept[..]);
}

#[tokio::test]
async fn connection_refused_is_network_error() {
    let t = TestData::new();
    let part = t.paths.partial_dir().join("x.part");
    let err = download(
        &client().unwrap(),
        &format!("{}/x", closed_port_url()),
        &part,
        |_| {},
        &CancelFlag::new(),
    )
    .await
    .unwrap_err();
    assert!(matches!(err, RemoteError::Network(_)), "{err:?}");
    assert_eq!(err.code(), "network");
}

#[tokio::test]
async fn missing_file_is_http_error() {
    let t = TestData::new();
    let base = serve(t.dir.path().to_path_buf()).await;
    let part = t.paths.partial_dir().join("x.part");
    let err = download(
        &client().unwrap(),
        &format!("{base}/files/nope"),
        &part,
        |_| {},
        &CancelFlag::new(),
    )
    .await
    .unwrap_err();
    assert!(
        matches!(err, RemoteError::Http { status: 404, .. }),
        "{err:?}"
    );
}

#[tokio::test]
async fn install_rejects_checksum_mismatch() {
    let t = TestData::new();
    let base = serve(t.dir.path().to_path_buf()).await;
    let mut item = publish_fixture(t.dir.path(), &format!("{base}/files"), "cat-a", "1");
    item.sha256 = "f".repeat(64);
    let part = item.part_path(&t.paths);
    download(
        &client().unwrap(),
        &item.url,
        &part,
        |_| {},
        &CancelFlag::new(),
    )
    .await
    .unwrap();
    let db = t.db();
    let err = install_from_part(&db, &t.paths, &item, &part, &CancelFlag::new()).unwrap_err();
    assert!(matches!(err, CoreError::Integrity(_)), "{err:?}");
    assert!(!part.exists());
    assert!(!registry::exists(&db, "cat-a").unwrap());
}

#[tokio::test]
async fn download_and_install_end_to_end() {
    let t = TestData::new();
    let base = serve(t.dir.path().to_path_buf()).await;
    let item = publish_fixture(t.dir.path(), &format!("{base}/files"), "cat-a", "1");
    let part = item.part_path(&t.paths);
    download(
        &client().unwrap(),
        &item.url,
        &part,
        |_| {},
        &CancelFlag::new(),
    )
    .await
    .unwrap();
    install_from_part(&t.db(), &t.paths, &item, &part, &CancelFlag::new()).unwrap();
    assert!(registry::exists(&t.db(), "cat-a").unwrap());
}

#[tokio::test]
async fn catalog_live_then_cached() {
    let t = TestData::new();
    let base = serve(t.dir.path().to_path_buf()).await;
    let item = publish_fixture(t.dir.path(), &format!("{base}/files"), "cat-a", "1");
    std::fs::write(t.dir.path().join("catalog.json"), catalog_json(&[item])).unwrap();
    let c = client().unwrap();

    let live = fetch_catalog(&c, &format!("{base}/files/catalog.json"), &t.paths)
        .await
        .unwrap();
    assert!(!live.offline);
    assert_eq!(live.catalog.dictionaries.len(), 1);
    assert!(t.paths.catalog_cache().exists());

    let off = fetch_catalog(&c, &format!("{}/catalog.json", closed_port_url()), &t.paths)
        .await
        .unwrap();
    assert!(off.offline);
    assert_eq!(off.catalog, live.catalog);
    assert_eq!(off.fetched_at, live.fetched_at);
}

#[tokio::test]
async fn catalog_offline_without_cache_fails() {
    let t = TestData::new();
    let err = fetch_catalog(
        &client().unwrap(),
        &format!("{}/catalog.json", closed_port_url()),
        &t.paths,
    )
    .await
    .unwrap_err();
    assert_eq!(err.code(), "network");
}

#[tokio::test]
async fn invalid_catalog_is_data_error() {
    let t = TestData::new();
    std::fs::write(t.dir.path().join("catalog.json"), r#"{"format":1}"#).unwrap();
    let base = serve(t.dir.path().to_path_buf()).await;
    let err = fetch_catalog(
        &client().unwrap(),
        &format!("{base}/files/catalog.json"),
        &t.paths,
    )
    .await
    .unwrap_err();
    assert_eq!(err.code(), "data");
}

#[tokio::test]
async fn insecure_catalog_url_is_refused() {
    let t = TestData::new();
    let err = fetch_catalog(
        &client().unwrap(),
        "http://example.org/catalog.json",
        &t.paths,
    )
    .await
    .unwrap_err();
    assert_eq!(err.code(), "usage");
}

// ------------------------------------------------------------------ 002 T027: models

use offlinegloss_core::llm::catalog::ModelCatalog;
use offlinegloss_core::test_util::llm::{model_catalog_json, publish_test_model};
use offlinegloss_remote::catalog_fetch::{fetch_model_catalog, local_model_catalog};

#[tokio::test]
async fn model_download_resumes_and_verifies() {
    let t = TestData::new();
    let src = tempfile::tempdir().unwrap();
    let base = serve(src.path().to_path_buf()).await;
    let m = publish_test_model(src.path(), &format!("{base}/files"), "tiny", "1");
    let full = std::fs::read(src.path().join("tiny-1.gguf")).unwrap();

    // Interrupted download: the first half is already in the .part.
    let part = m.part_path(&t.paths);
    std::fs::write(&part, &full[..full.len() / 2]).unwrap();
    let p = download(
        &client().unwrap(),
        &m.url,
        &part,
        |_| {},
        &CancelFlag::new(),
    )
    .await
    .unwrap();
    assert!(p.resumed);
    assert_eq!(std::fs::read(&part).unwrap(), full);

    let config = t.dir.path().join("config.toml");
    let out = offlinegloss_core::llm::install::install_from_part(
        &t.db(),
        &t.paths,
        &config,
        &m,
        &part,
        &CancelFlag::new(),
    )
    .unwrap();
    assert_eq!(out.model.id, "tiny");
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn disk_full_is_a_clear_error() {
    let t = TestData::new();
    payload(t.dir.path());
    let base = serve(t.dir.path().to_path_buf()).await;
    // Every write to /dev/full fails with ENOSPC.
    let err = download(
        &client().unwrap(),
        &format!("{base}/files/big.bin"),
        Path::new("/dev/full"),
        |_| {},
        &CancelFlag::new(),
    )
    .await
    .unwrap_err();
    assert!(matches!(err, RemoteError::DiskFull { .. }), "{err:?}");
    assert_eq!(err.code(), "data");
    assert!(err.to_string().contains("run the same command again"));
}

#[tokio::test]
async fn model_catalog_newer_fetched_copy_is_used_and_cached() {
    let t = TestData::new();
    let src = tempfile::tempdir().unwrap();
    let base = serve(src.path().to_path_buf()).await;
    let m = publish_test_model(src.path(), &format!("{base}/files"), "tiny", "1");
    std::fs::write(src.path().join("models.json"), model_catalog_json(&[m])).unwrap();

    let url = format!("{base}/files/models.json");
    let c = fetch_model_catalog(&client().unwrap(), &url, &t.paths)
        .await
        .unwrap();
    assert_eq!((c.source, c.offline), ("fetched", false));
    assert_eq!(c.catalog.models[0].id, "tiny");
    assert_eq!(local_model_catalog(&t.paths).source, "cached");

    // Offline: cached copy, marked offline, not an error.
    let c = fetch_model_catalog(&client().unwrap(), &closed_port_url(), &t.paths)
        .await
        .unwrap();
    assert_eq!((c.catalog.models[0].id.as_str(), c.offline), ("tiny", true));
}

#[tokio::test]
async fn model_catalog_older_than_builtin_is_ignored() {
    let t = TestData::new();
    let src = tempfile::tempdir().unwrap();
    let base = serve(src.path().to_path_buf()).await;
    let mut old: serde_json::Value =
        serde_json::from_str(&model_catalog_json(&[publish_test_model(
            src.path(),
            &format!("{base}/files"),
            "tiny",
            "1",
        )]))
        .unwrap();
    old["generated_at"] = "2020-01-01T00:00:00Z".into();
    std::fs::write(src.path().join("models.json"), old.to_string()).unwrap();
    let c = fetch_model_catalog(
        &client().unwrap(),
        &format!("{base}/files/models.json"),
        &t.paths,
    )
    .await
    .unwrap();
    assert_eq!(c.source, "builtin");
    assert_eq!(c.catalog, ModelCatalog::builtin());

    // Offline without any cache: the built-in catalog.
    let fresh = TestData::new();
    let c = fetch_model_catalog(&client().unwrap(), &closed_port_url(), &fresh.paths)
        .await
        .unwrap();
    assert_eq!((c.source, c.offline), ("builtin", true));
}
