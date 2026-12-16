//! User database migrations: 003 T007 (data-model.md §2 ai_history.server) and 008 T005
//! (data-model.md §5).

use offlinegloss_core::test_util::TestData;
use offlinegloss_core::userdata::ai_history::{self, AiKind, NewAiItem};
use offlinegloss_core::userdata::db::UserDb;

fn item(server: Option<&str>) -> NewAiItem<'_> {
    NewAiItem {
        kind: AiKind::Translate,
        input: "Я читаю книгу.",
        context: None,
        source_lang: "ru",
        target_lang: "zh",
        result: "我在读书。",
        model_id: "gen",
        prompt_version: 1,
        server,
    }
}

#[test]
fn version_2_database_migrates_with_null_server() {
    let t = TestData::new();
    let path = t.paths.user_db();
    let _ = std::fs::remove_file(&path);
    {
        let old = UserDb::open_at_version(&path, 2).unwrap();
        assert_eq!(old.schema_version().unwrap(), 2);
        // A row as a 002/007 binary writes it: no `server` column yet.
        old.conn()
            .execute(
                "INSERT INTO ai_history (kind, input, context, source_lang, target_lang, result,
                                         model_id, prompt_version, favorite, created_at)
                 VALUES ('translate', 'Привет', NULL, 'ru', 'en', 'Hello', 'gen', 1, 0,
                         '2026-12-01T10:00:00.000Z')",
                [],
            )
            .unwrap();
    }
    let db = UserDb::open(&path).unwrap();
    assert_eq!(db.schema_version().unwrap(), 4);
    let old = ai_history::list(&db, None, None, 10).unwrap();
    assert_eq!(old.len(), 1);
    assert_eq!(old[0].server, None);

    let remote = ai_history::record(&db, &item(Some("192.168.1.20:7737"))).unwrap();
    let local = ai_history::record(&db, &item(None)).unwrap();
    assert_eq!(
        ai_history::get(&db, remote)
            .unwrap()
            .unwrap()
            .server
            .as_deref(),
        Some("192.168.1.20:7737")
    );
    assert_eq!(ai_history::get(&db, local).unwrap().unwrap().server, None);

    // Opening again changes nothing.
    drop(db);
    assert_eq!(UserDb::open(&path).unwrap().schema_version().unwrap(), 4);
}

#[test]
fn version_3_database_migrates_to_4_and_keeps_its_rows() {
    let t = TestData::new();
    let path = t.paths.user_db();
    let _ = std::fs::remove_file(&path);
    {
        let old = UserDb::open_at_version(&path, 3).unwrap();
        assert_eq!(old.schema_version().unwrap(), 3);
        ai_history::record(&old, &item(Some("desk:7737"))).unwrap();
    }
    let db = UserDb::open(&path).unwrap();
    assert_eq!(db.schema_version().unwrap(), 4);
    assert_eq!(ai_history::list(&db, None, None, 10).unwrap().len(), 1);

    let run = |sql: &str| db.conn().execute(sql, []);
    run("INSERT INTO write_words VALUES ('kubectl', 't')").unwrap();
    assert!(run("INSERT INTO write_words VALUES ('kubectl', 't')").is_err());
    run("INSERT INTO write_dismissed VALUES (zeroblob(32), 't')").unwrap();
    assert!(run("INSERT INTO write_dismissed VALUES (zeroblob(32), 't')").is_err());
    assert!(run("INSERT INTO write_dismissed VALUES (zeroblob(31), 't')").is_err());
    run("INSERT INTO write_key VALUES (1, randomblob(32))").unwrap();
    assert!(run("INSERT INTO write_key VALUES (2, randomblob(32))").is_err());
}
