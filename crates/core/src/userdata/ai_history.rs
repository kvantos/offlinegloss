//! History of AI translations and explanations (data-model.md §2 `ai_history`, FR-025).
//! Only completed results are recorded; a favorite is the row's `favorite` flag.

use rusqlite::{OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

use super::db::UserDb;
use super::history::{self, HistoryItem, now_millis};
use crate::{CoreError, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AiKind {
    Translate,
    Explain,
}

impl AiKind {
    pub fn as_str(self) -> &'static str {
        match self {
            AiKind::Translate => "translate",
            AiKind::Explain => "explain",
        }
    }

    fn parse(s: &str) -> AiKind {
        if s == "explain" {
            AiKind::Explain
        } else {
            AiKind::Translate
        }
    }
}

/// A row of `ai_history` (data-model.md §2 AiHistory.*).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AiItem {
    pub id: i64,
    pub kind: AiKind,
    pub input: String,
    pub context: Option<String>,
    pub source_lang: String,
    pub target_lang: String,
    /// Translation text, or the JSON of the `Explanation`.
    pub result: String,
    pub model_id: String,
    pub prompt_version: u32,
    pub favorite: bool,
    pub created_at: String,
    /// `host:port` of the server that produced the item; `None` for local items
    /// (specs/003-home-server data-model.md §2 ai_history.server).
    pub server: Option<String>,
}

/// What [`record`] stores.
#[derive(Debug, Clone, Copy)]
pub struct NewAiItem<'a> {
    pub kind: AiKind,
    pub input: &'a str,
    pub context: Option<&'a str>,
    pub source_lang: &'a str,
    pub target_lang: &'a str,
    pub result: &'a str,
    pub model_id: &'a str,
    pub prompt_version: u32,
    /// `host:port` of the server that produced it; `None` when made locally.
    pub server: Option<&'a str>,
}

const COLUMNS: &str = "id, kind, input, context, source_lang, target_lang, result, model_id, \
                       prompt_version, favorite, created_at, server";

fn from_row(r: &Row<'_>) -> rusqlite::Result<AiItem> {
    Ok(AiItem {
        id: r.get(0)?,
        kind: AiKind::parse(&r.get::<_, String>(1)?),
        input: r.get(2)?,
        context: r.get(3)?,
        source_lang: r.get(4)?,
        target_lang: r.get(5)?,
        result: r.get(6)?,
        model_id: r.get(7)?,
        prompt_version: r.get(8)?,
        favorite: r.get(9)?,
        created_at: r.get(10)?,
        server: r.get(11)?,
    })
}

/// Records a completed result; returns its id.
pub fn record(db: &UserDb, item: &NewAiItem<'_>) -> Result<i64> {
    if item.input.trim().is_empty() {
        return Err(CoreError::InvalidInput("input must not be empty".into()));
    }
    db.conn().execute(
        "INSERT INTO ai_history (kind, input, context, source_lang, target_lang, result,
                                 model_id, prompt_version, favorite, created_at, server)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, ?9, ?10)",
        params![
            item.kind.as_str(),
            item.input,
            item.context,
            item.source_lang,
            item.target_lang,
            item.result,
            item.model_id,
            item.prompt_version,
            now_millis(),
            item.server,
        ],
    )?;
    Ok(db.conn().last_insert_rowid())
}

/// Newest first; `search` matches the input or the result, ignoring case.
pub fn list(
    db: &UserDb,
    kind: Option<AiKind>,
    search: Option<&str>,
    limit: usize,
) -> Result<Vec<AiItem>> {
    let mut stmt = db.conn().prepare(&format!(
        "SELECT {COLUMNS} FROM ai_history
         WHERE (?1 IS NULL OR kind = ?1)
           AND (?2 IS NULL OR instr(lower(input), lower(?2)) > 0
                           OR instr(lower(result), lower(?2)) > 0)
         ORDER BY created_at DESC, id DESC LIMIT ?3"
    ))?;
    let rows = stmt.query_map(
        params![kind.map(AiKind::as_str), search, limit as i64],
        from_row,
    )?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn get(db: &UserDb, id: i64) -> Result<Option<AiItem>> {
    Ok(db
        .conn()
        .query_row(
            &format!("SELECT {COLUMNS} FROM ai_history WHERE id = ?1"),
            [id],
            from_row,
        )
        .optional()?)
}

fn not_found(id: i64) -> CoreError {
    CoreError::NotFound(format!("history item #{id} does not exist"))
}

/// Deletes one item (favorite or not).
pub fn delete(db: &UserDb, id: i64) -> Result<()> {
    match db
        .conn()
        .execute("DELETE FROM ai_history WHERE id = ?1", [id])?
    {
        0 => Err(not_found(id)),
        _ => Ok(()),
    }
}

/// Deletes every item that is not a favorite (favorites survive clearing, as in 001).
pub fn clear(db: &UserDb) -> Result<usize> {
    Ok(db
        .conn()
        .execute("DELETE FROM ai_history WHERE favorite = 0", [])?)
}

pub fn set_favorite(db: &UserDb, id: i64, favorite: bool) -> Result<()> {
    match db.conn().execute(
        "UPDATE ai_history SET favorite = ?2 WHERE id = ?1",
        params![id, favorite],
    )? {
        0 => Err(not_found(id)),
        _ => Ok(()),
    }
}

/// Favorite items, newest first.
pub fn favorites(db: &UserDb) -> Result<Vec<AiItem>> {
    let mut stmt = db.conn().prepare(&format!(
        "SELECT {COLUMNS} FROM ai_history WHERE favorite = 1 ORDER BY created_at DESC, id DESC"
    ))?;
    let rows = stmt.query_map([], from_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Kinds of `history list --kind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryKind {
    All,
    Lookup,
    Ai(AiKind),
}

/// One row of the merged history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HistoryEntry {
    Lookup(HistoryItem),
    Ai(AiItem),
}

impl HistoryEntry {
    /// Time used for ordering: last lookup, or creation of the AI item.
    pub fn time(&self) -> &str {
        match self {
            HistoryEntry::Lookup(h) => &h.last_at,
            HistoryEntry::Ai(a) => &a.created_at,
        }
    }
}

/// Lookups and AI items merged by time, newest first.
pub fn merged(
    db: &UserDb,
    kind: HistoryKind,
    search: Option<&str>,
    limit: usize,
) -> Result<Vec<HistoryEntry>> {
    let mut all: Vec<HistoryEntry> = Vec::new();
    if matches!(kind, HistoryKind::All | HistoryKind::Lookup) {
        all.extend(
            history::list(db, search, limit)?
                .into_iter()
                .map(HistoryEntry::Lookup),
        );
    }
    let ai_kind = match kind {
        HistoryKind::All => Some(None),
        HistoryKind::Ai(k) => Some(Some(k)),
        HistoryKind::Lookup => None,
    };
    if let Some(k) = ai_kind {
        all.extend(
            list(db, k, search, limit)?
                .into_iter()
                .map(HistoryEntry::Ai),
        );
    }
    // Stable sort: equal times keep each source's own order.
    all.sort_by(|a, b| b.time().cmp(a.time()));
    all.truncate(limit);
    Ok(all)
}
