//! `user.db`: open with WAL + busy timeout and apply schema migrations
//! (data-model.md §2).

use std::path::Path;
use std::time::Duration;

use rusqlite::Connection;

use crate::Result;

/// Migration N (1-based) is `MIGRATIONS[N - 1]`. Never edit a released migration.
const MIGRATIONS: &[&str] = &[
    // 1: registry, history, favorites
    "
    CREATE TABLE dictionaries (
        id           TEXT PRIMARY KEY,
        file         TEXT NOT NULL,
        origin       TEXT NOT NULL CHECK (origin IN ('catalog', 'stardict')),
        version      TEXT NOT NULL,
        enabled      INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
        position     INTEGER NOT NULL UNIQUE,
        installed_at TEXT NOT NULL
    );
    CREATE TABLE history (
        query_key TEXT PRIMARY KEY,
        query     TEXT NOT NULL,
        lang      TEXT NOT NULL,
        first_at  TEXT NOT NULL,
        last_at   TEXT NOT NULL,
        count     INTEGER NOT NULL CHECK (count >= 1)
    );
    CREATE INDEX history_last_at ON history (last_at);
    CREATE TABLE favorites (
        id       INTEGER PRIMARY KEY,
        query    TEXT NOT NULL,
        lang     TEXT NOT NULL,
        dict_id  TEXT,
        headword TEXT,
        added_at TEXT NOT NULL
    );
    CREATE UNIQUE INDEX favorites_unique
        ON favorites (query, lang, COALESCE(dict_id, ''), COALESCE(headword, ''));
    ",
    // 2: installed language models and AI history (specs/002-local-llm data-model.md §2)
    "
    CREATE TABLE models (
        id           TEXT PRIMARY KEY,
        origin       TEXT NOT NULL CHECK (origin IN ('catalog', 'file')),
        path         TEXT NOT NULL,
        name         TEXT NOT NULL,
        version      TEXT NOT NULL,
        file_size    INTEGER NOT NULL,
        sha256       TEXT,
        meta         TEXT NOT NULL,
        installed_at TEXT NOT NULL
    );
    CREATE TABLE ai_history (
        id             INTEGER PRIMARY KEY,
        kind           TEXT NOT NULL CHECK (kind IN ('translate', 'explain')),
        input          TEXT NOT NULL,
        context        TEXT,
        source_lang    TEXT NOT NULL,
        target_lang    TEXT NOT NULL,
        result         TEXT NOT NULL,
        model_id       TEXT NOT NULL,
        prompt_version INTEGER NOT NULL,
        favorite       INTEGER NOT NULL DEFAULT 0 CHECK (favorite IN (0, 1)),
        created_at     TEXT NOT NULL
    );
    CREATE INDEX ai_history_created_at ON ai_history (created_at);
    ",
    // 3: the server that produced an AI history item (specs/003-home-server data-model.md
    // §2 ai_history.server); NULL for local items.
    "
    ALTER TABLE ai_history ADD COLUMN server TEXT;
    ",
    // 4: writing assistant (specs/008-writing-assistant data-model.md §5): the user's own
    // words, and dismissed findings as keyed hashes from which no text can be read.
    "
    CREATE TABLE write_words (
        word     TEXT PRIMARY KEY NOT NULL,
        added_at TEXT NOT NULL
    );
    CREATE TABLE write_dismissed (
        mark     BLOB PRIMARY KEY NOT NULL CHECK (length(mark) = 32),
        added_at TEXT NOT NULL
    );
    CREATE TABLE write_key (
        id  INTEGER PRIMARY KEY CHECK (id = 1),
        key BLOB NOT NULL CHECK (length(key) = 32)
    );
    ",
];

const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// Retries `f` while SQLite reports the database as busy/locked, up to [`BUSY_TIMEOUT`].
fn retry_busy<T>(mut f: impl FnMut() -> rusqlite::Result<T>) -> Result<T> {
    let start = std::time::Instant::now();
    let mut delay = Duration::from_millis(5);
    loop {
        match f() {
            Err(rusqlite::Error::SqliteFailure(e, _))
                if matches!(
                    e.code,
                    rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked
                ) && start.elapsed() < BUSY_TIMEOUT =>
            {
                std::thread::sleep(delay);
                delay = (delay * 2).min(Duration::from_millis(200));
            }
            other => return Ok(other?),
        }
    }
}

pub struct UserDb {
    conn: Connection,
}

impl UserDb {
    pub fn open(path: &Path) -> Result<Self> {
        Self::open_upto(path, MIGRATIONS.len())
    }

    /// A database migrated only to `version`, as an older release left it (migration
    /// tests).
    #[cfg(feature = "test-util")]
    pub fn open_at_version(path: &Path, version: usize) -> Result<Self> {
        Self::open_upto(path, version.min(MIGRATIONS.len()))
    }

    fn open_upto(path: &Path, version: usize) -> Result<Self> {
        let conn = Connection::open(path)?;
        conn.busy_timeout(BUSY_TIMEOUT)?;
        // Switching to WAL does not go through the busy handler, so concurrent
        // first opens (e.g. two CLI processes) must retry explicitly.
        retry_busy(|| conn.pragma_update(None, "journal_mode", "WAL"))?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let mut db = Self { conn };
        retry_busy(|| db.migrate_once(version))?;
        Ok(db)
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    pub fn schema_version(&self) -> Result<u32> {
        Ok(self
            .conn
            .query_row("SELECT version FROM schema_version", [], |r| r.get(0))?)
    }

    fn migrate_once(&mut self, upto: usize) -> rusqlite::Result<()> {
        // IMMEDIATE takes the write lock up front so concurrent processes
        // cannot both apply the same migration.
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        tx.execute_batch("CREATE TABLE IF NOT EXISTS schema_version (version INTEGER NOT NULL)")?;
        let current: Option<u32> = tx
            .query_row("SELECT version FROM schema_version", [], |r| r.get(0))
            .ok();
        if current.is_none() {
            tx.execute("INSERT INTO schema_version (version) VALUES (0)", [])?;
        }
        let current = current.unwrap_or(0) as usize;
        for (i, sql) in MIGRATIONS.iter().enumerate().take(upto).skip(current) {
            tx.execute_batch(sql)?;
            tx.execute("UPDATE schema_version SET version = ?1", [i as u32 + 1])?;
        }
        tx.commit()?;
        Ok(())
    }
}

/// Current time as RFC 3339 (UTC), for `*_at` columns.
pub fn now_rfc3339() -> String {
    time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .expect("RFC 3339 formatting cannot fail for valid UTC times")
}
