//! T011: user.db open/migrate (data-model.md §2).

use offlinegloss_core::userdata::db::UserDb;

#[test]
fn fresh_db_has_schema() {
    let dir = tempfile::tempdir().unwrap();
    let db = UserDb::open(&dir.path().join("user.db")).unwrap();
    assert_eq!(db.schema_version().unwrap(), 2);
    for table in [
        "dictionaries",
        "history",
        "favorites",
        "models",
        "ai_history",
    ] {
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
    assert_eq!(db.schema_version().unwrap(), 2);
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

/// 002 T011: a feature-001 database (schema version 1) upgrades to version 2 with the
/// `models` and `ai_history` tables; existing rows are kept.
#[test]
fn migration_2_upgrades_a_001_database() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("user.db");
    {
        // The exact schema 001 shipped (migration 1), written without migration 2.
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE schema_version (version INTEGER NOT NULL);
             INSERT INTO schema_version VALUES (1);
             CREATE TABLE dictionaries (id TEXT PRIMARY KEY, file TEXT NOT NULL,
                 origin TEXT NOT NULL, version TEXT NOT NULL, enabled INTEGER NOT NULL DEFAULT 1,
                 position INTEGER NOT NULL UNIQUE, installed_at TEXT NOT NULL);
             CREATE TABLE history (query_key TEXT PRIMARY KEY, query TEXT NOT NULL,
                 lang TEXT NOT NULL, first_at TEXT NOT NULL, last_at TEXT NOT NULL,
                 count INTEGER NOT NULL CHECK (count >= 1));
             CREATE TABLE favorites (id INTEGER PRIMARY KEY, query TEXT NOT NULL,
                 lang TEXT NOT NULL, dict_id TEXT, headword TEXT, added_at TEXT NOT NULL);
             INSERT INTO history VALUES ('книга|ru', 'книга', 'ru', 't1', 't2', 3);",
        )
        .unwrap();
    }
    let db = UserDb::open(&path).unwrap();
    assert_eq!(db.schema_version().unwrap(), 2);
    let count: i64 = db
        .conn()
        .query_row(
            "SELECT count FROM history WHERE query = 'книга'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 3);
    let index: i64 = db
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND tbl_name = 'ai_history'
             AND sql LIKE '%created_at%'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(index, 1);
}

#[test]
fn migration_2_constraints() {
    let dir = tempfile::tempdir().unwrap();
    let db = UserDb::open(&dir.path().join("user.db")).unwrap();
    let c = db.conn();
    let model = "INSERT INTO models (id, origin, path, name, version, file_size, sha256, meta,
                 installed_at) VALUES (?1, ?2, 'p', 'n', 'v', 1, NULL, '{}', 't')";
    c.execute(model, ["m1", "catalog"]).unwrap();
    c.execute(model, ["m2", "file"]).unwrap();
    assert!(
        c.execute(model, ["m3", "other"]).is_err(),
        "origin is catalog|file"
    );
    assert!(
        c.execute(model, ["m1", "file"]).is_err(),
        "id is the primary key"
    );

    let ai = "INSERT INTO ai_history (kind, input, context, source_lang, target_lang, result,
              model_id, prompt_version, created_at) VALUES (?1, 'x', NULL, 'ru', 'en', 'r', 'm1',
              1, 't')";
    c.execute(ai, ["translate"]).unwrap();
    c.execute(ai, ["explain"]).unwrap();
    assert!(
        c.execute(ai, ["lookup"]).is_err(),
        "kind is translate|explain"
    );
    let fav: i64 = c
        .query_row("SELECT favorite FROM ai_history LIMIT 1", [], |r| r.get(0))
        .unwrap();
    assert_eq!(fav, 0, "favorite defaults to 0");
}
