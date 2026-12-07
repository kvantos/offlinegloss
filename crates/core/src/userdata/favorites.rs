//! Favorites (data-model.md §2 `favorites`; spec US4). A favorite is a word
//! (query + language), optionally pinned to one entry by dictionary id and
//! headword. Favorites survive history clearing and dictionary removal.

use rusqlite::params;
use serde::Serialize;

use super::db::{UserDb, now_rfc3339};
use crate::{CoreError, Result};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Favorite {
    pub query: String,
    pub lang: String,
    pub dict_id: Option<String>,
    pub headword: Option<String>,
    pub added_at: String,
    /// `false` when `dict_id` names a dictionary that is no longer installed.
    pub dict_installed: bool,
}

/// A specific entry: `(dict_id, headword)`.
pub type EntryRef<'a> = Option<(&'a str, &'a str)>;

/// Adds a favorite. Returns `false` if it already existed (nothing changes).
pub fn add(db: &UserDb, query: &str, lang: &str, entry: EntryRef<'_>) -> Result<bool> {
    let query = query.trim();
    if query.is_empty() {
        return Err(CoreError::InvalidInput("query must not be empty".into()));
    }
    let n = db.conn().execute(
        "INSERT OR IGNORE INTO favorites (query, lang, dict_id, headword, added_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            query,
            lang,
            entry.map(|e| e.0),
            entry.map(|e| e.1),
            now_rfc3339()
        ],
    )?;
    Ok(n == 1)
}

/// Removes a favorite; [`CoreError::NotFound`] if there is no such favorite.
pub fn remove(db: &UserDb, query: &str, lang: &str, entry: EntryRef<'_>) -> Result<()> {
    let n = db.conn().execute(
        "DELETE FROM favorites
         WHERE query = ?1 AND lang = ?2
           AND COALESCE(dict_id, '') = COALESCE(?3, '')
           AND COALESCE(headword, '') = COALESCE(?4, '')",
        params![query.trim(), lang, entry.map(|e| e.0), entry.map(|e| e.1)],
    )?;
    if n == 0 {
        return Err(CoreError::NotFound(format!("'{query}' is not a favorite")));
    }
    Ok(())
}

/// All favorites, newest first.
pub fn list(db: &UserDb) -> Result<Vec<Favorite>> {
    let mut stmt = db.conn().prepare(
        "SELECT f.query, f.lang, f.dict_id, f.headword, f.added_at,
                f.dict_id IS NULL OR EXISTS (SELECT 1 FROM dictionaries d WHERE d.id = f.dict_id)
         FROM favorites f
         ORDER BY f.added_at DESC, f.id DESC",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(Favorite {
            query: r.get(0)?,
            lang: r.get(1)?,
            dict_id: r.get(2)?,
            headword: r.get(3)?,
            added_at: r.get(4)?,
            dict_installed: r.get(5)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
