//! T069 / SC-004: with the catalog server unreachable, every command except
//! catalog listing and install/update works; those exit 3 (`network`).

use assert_cmd::Command;
use offlinegloss_core::test_util::{StardictSpec, TestData, write_stardict};

fn closed_port() -> u16 {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    l.local_addr().unwrap().port()
}

fn run(t: &TestData, args: &[&str]) -> (i32, String) {
    let o = Command::cargo_bin("offlinegloss")
        .unwrap()
        .arg("--data-dir")
        .arg(t.paths.data_dir())
        .args(["--color", "never"])
        .env("OFFLINEGLOSS_CONFIG", t.dir.path().join("config.toml"))
        .env_remove("OFFLINEGLOSS_DATA_DIR")
        // Any proxy would make "unreachable" depend on the environment.
        .env_remove("HTTPS_PROXY")
        .env_remove("https_proxy")
        .env_remove("ALL_PROXY")
        .env_remove("all_proxy")
        .args(args)
        .output()
        .unwrap();
    let all = format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    (o.status.code().unwrap(), all)
}

#[test]
fn everything_but_catalog_and_install_works_offline() {
    let t = TestData::with_fixtures();
    let port = closed_port();
    std::fs::write(
        t.dir.path().join("config.toml"),
        format!("catalog_url = \"http://127.0.0.1:{port}/catalog.json\"\n"),
    )
    .unwrap();
    let src = t.dir.path().join("sd");
    std::fs::create_dir_all(&src).unwrap();
    let ifo = write_stardict(&src, "dict", &StardictSpec::html());
    let ifo = ifo.to_str().unwrap();

    let offline_ok: &[&[&str]] = &[
        &["lookup", "книгами"],
        &["lookup", "tushuguan"],
        &["suggest", "кни"],
        &["dict", "list"],
        &["dict", "info", "test-zh-en"],
        &["dict", "disable", "test-en"],
        &["dict", "enable", "test-en"],
        &["dict", "move", "test-en", "--to", "0"],
        &["dict", "import", ifo],
        &["lookup", "том"],
        &["dict", "remove", "test-stardict-russian-english", "--yes"],
        &["history", "list"],
        &["history", "delete", "том"],
        &["fav", "add", "книга"],
        &["fav", "list"],
        &["fav", "remove", "книга"],
        &["config", "get", "catalog_url"],
        &["config", "set", "output.color", "never"],
        &["history", "clear", "--yes"],
    ];
    for args in offline_ok {
        let (code, out) = run(&t, args);
        assert_eq!(code, 0, "{args:?} must work offline:\n{out}");
    }

    for args in [
        &["dict", "catalog"][..],
        &["dict", "install", "cc-cedict"][..],
        &["dict", "update"][..],
    ] {
        let (code, out) = run(&t, args);
        assert_eq!(code, 3, "{args:?} must report a network error:\n{out}");
    }
}
