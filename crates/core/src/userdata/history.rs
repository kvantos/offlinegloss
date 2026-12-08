//! Lookup history (data-model.md §2 `history`; spec US4).
//!
//! One row per normalized query and language: repeated lookups update the
//! row (`count`, `last_at`) instead of adding new ones.

use rusqlite::{OptionalExtension, params};
use serde::Serialize;

use super::db::UserDb;
use crate::normalize::normalize_key;
use crate::{CoreError, Result};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HistoryItem {
    pub query: String,
    pub lang: String,
    pub first_at: String,
    pub last_at: String,
    pub count: i64,
}

/// RFC 3339 UTC with fixed millisecond precision, so that string order is
/// time order and quick successive lookups still sort correctly.
pub(crate) fn now_millis() -> String {
    let now = time::OffsetDateTime::now_utc();
    let fmt = time::macros::format_description!(
        "[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond digits:3]Z"
    );
    now.format(&fmt).expect("valid UTC time formats")
}

fn query_key(query: &str, lang: &str) -> String {
    format!("{}|{lang}", normalize_key(query))
}

/// Records a lookup of `query` in `lang` (`zh`/`en`/`ru`/`und`).
pub fn record(db: &UserDb, query: &str, lang: &str) -> Result<()> {
    let query = query.trim();
    if query.is_empty() {
        return Err(CoreError::InvalidInput("query must not be empty".into()));
    }
    let now = now_millis();
    // A single statement: concurrent processes serialize on the write lock
    // and each increment is kept.
    db.conn().execute(
        "INSERT INTO history (query_key, query, lang, first_at, last_at, count)
         VALUES (?1, ?2, ?3, ?4, ?4, 1)
         ON CONFLICT (query_key) DO UPDATE SET
             query = excluded.query,
             last_at = MAX(history.last_at, excluded.last_at),
             count = history.count + 1",
        params![query_key(query, lang), query, lang, now],
    )?;
    Ok(())
}

/// Newest first. `search` matches a substring of the normalized query.
pub fn list(db: &UserDb, search: Option<&str>, limit: usize) -> Result<Vec<HistoryItem>> {
    let needle = search.map(normalize_key).unwrap_or_default();
    let mut stmt = db.conn().prepare(
        "SELECT query, lang, first_at, last_at, count FROM history
         WHERE ?1 = '' OR instr(substr(query_key, 1, length(query_key) - length(lang) - 1), ?1) > 0
         ORDER BY last_at DESC, query_key
         LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![needle, limit as i64], |r| {
        Ok(HistoryItem {
            query: r.get(0)?,
            lang: r.get(1)?,
            first_at: r.get(2)?,
            last_at: r.get(3)?,
            count: r.get(4)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Deletes the entry for `query` (in `lang`, or in every language).
/// Returns the number of rows removed; [`CoreError::NotFound`] if none.
pub fn delete(db: &UserDb, query: &str, lang: Option<&str>) -> Result<usize> {
    let norm = normalize_key(query);
    let n = match lang {
        Some(l) => db
            .conn()
            .execute("DELETE FROM history WHERE query_key = ?1", [query_key(query, l)])?,
        None => db.conn().execute(
            "DELETE FROM history WHERE substr(query_key, 1, length(query_key) - length(lang) - 1) = ?1",
            [norm],
        )?,
    };
    if n == 0 {
        return Err(CoreError::NotFound(format!(
            "'{query}' is not in the history"
        )));
    }
    Ok(n)
}

/// Removes all history; favorites are not touched. Returns the number removed.
pub fn clear(db: &UserDb) -> Result<usize> {
    Ok(db.conn().execute("DELETE FROM history", [])?)
}

/// The entry for `query` in `lang`, if recorded.
pub fn get(db: &UserDb, query: &str, lang: &str) -> Result<Option<HistoryItem>> {
    Ok(db
        .conn()
        .query_row(
            "SELECT query, lang, first_at, last_at, count FROM history WHERE query_key = ?1",
            [query_key(query, lang)],
            |r| {
                Ok(HistoryItem {
                    query: r.get(0)?,
                    lang: r.get(1)?,
                    first_at: r.get(2)?,
                    last_at: r.get(3)?,
                    count: r.get(4)?,
                })
            },
        )
        .optional()?)
}
