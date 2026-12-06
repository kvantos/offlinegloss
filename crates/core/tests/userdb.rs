//! T011: user.db open/migrate (data-model.md §2).

use offlinegloss_core::userdata::db::UserDb;

#[test]
fn fresh_db_has_schema() {
    let dir = tempfile::tempdir().unwrap();
    let db = UserDb::open(&dir.path().join("user.db")).unwrap();
    assert_eq!(db.schema_version().unwrap(), 1);
    for table in ["dictionaries", "history", "favorites"] {
        let n: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
                [table],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 1, "{table}");
    }
}

#[test]
fn reopen_is_idempotent() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("user.db");
    drop(UserDb::open(&path).unwrap());
    let db = UserDb::open(&path).unwrap();
    assert_eq!(db.schema_version().unwrap(), 1);
}

#[test]
fn concurrent_open_and_write() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("user.db");
    let handles: Vec<_> = (0..4)
        .map(|i| {
            let path = path.clone();
            std::thread::spawn(move || {
                let db = UserDb::open(&path).unwrap();
                db.conn()
                    .execute(
                        "INSERT INTO history (query_key, query, lang, first_at, last_at, count)
                         VALUES (?1, 'q', 'en', 't', 't', 1)",
                        [format!("q{i}|en")],
                    )
                    .unwrap();
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
    let db = UserDb::open(&path).unwrap();
    let n: i64 = db
        .conn()
        .query_row("SELECT COUNT(*) FROM history", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 4);
}

#[test]
fn favorites_unique_with_nulls() {
    let dir = tempfile::tempdir().unwrap();
    let db = UserDb::open(&dir.path().join("user.db")).unwrap();
    let ins = "INSERT INTO favorites (query, lang, dict_id, headword, added_at)
               VALUES ('книга', 'ru', NULL, NULL, 't')";
    db.conn().execute(ins, []).unwrap();
    assert!(db.conn().execute(ins, []).is_err());
}
