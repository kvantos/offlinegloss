//! Installed-dictionary registry in `user.db` (data-model.md §2 Dictionaries).

use std::path::Path;

use rusqlite::{OptionalExtension, params};
use serde::Serialize;

use super::ogdict::{self, DictKind, DictMeta, Ogdict};
use crate::paths::Paths;
use crate::userdata::db::{UserDb, now_rfc3339};
use crate::{CoreError, Result};

/// A registry row plus the metadata read from its file.
#[derive(Debug, Clone, Serialize)]
pub struct InstalledDict {
    pub id: String,
    pub file: String,
    pub origin: String,
    pub version: String,
    pub enabled: bool,
    pub position: i64,
    pub installed_at: String,
    pub meta: DictMeta,
}

/// An enabled dictionary opened for lookup, in registry order.
#[derive(Debug)]
pub struct OpenDict {
    pub id: String,
    pub name: String,
    pub dict: Ogdict,
}

struct Row {
    id: String,
    file: String,
    origin: String,
    version: String,
    enabled: bool,
    position: i64,
    installed_at: String,
}

fn rows(db: &UserDb) -> Result<Vec<Row>> {
    let mut stmt = db.conn().prepare(
        "SELECT id, file, origin, version, enabled, position, installed_at
         FROM dictionaries ORDER BY position",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(Row {
            id: r.get(0)?,
            file: r.get(1)?,
            origin: r.get(2)?,
            version: r.get(3)?,
            enabled: r.get(4)?,
            position: r.get(5)?,
            installed_at: r.get(6)?,
        })
    })?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// Registers `dictionaries/<file>` (already in place) at the end of the order.
/// Writes Dictionaries.file/origin/version from the file's meta and
/// Dictionaries.installed_at = now. Fails with `Conflict` if the id exists.
pub fn register(db: &UserDb, paths: &Paths, file: &str) -> Result<InstalledDict> {
    let meta = ogdict::validate(&paths.dictionaries_dir().join(file))?;
    if exists(db, &meta.id)? {
        return Err(CoreError::Conflict(format!(
            "dictionary '{}' is already installed",
            meta.id
        )));
    }
    insert_row(db, file, &meta)?;
    get(db, paths, &meta.id)
}

pub(crate) fn insert_row(db: &UserDb, file: &str, meta: &DictMeta) -> Result<()> {
    db.conn().execute(
        "INSERT INTO dictionaries (id, file, origin, version, enabled, position, installed_at)
         VALUES (?1, ?2, ?3, ?4, 1,
                 (SELECT COALESCE(MAX(position) + 1, 0) FROM dictionaries), ?5)",
        params![
            meta.id,
            file,
            meta.origin.as_str(),
            meta.version,
            now_rfc3339()
        ],
    )?;
    Ok(())
}

/// Replaces file/origin/version/installed_at, keeping Dictionaries.enabled and
/// Dictionaries.position.
pub(crate) fn update_row(db: &UserDb, file: &str, meta: &DictMeta) -> Result<()> {
    db.conn().execute(
        "UPDATE dictionaries SET file = ?2, origin = ?3, version = ?4, installed_at = ?5
         WHERE id = ?1",
        params![
            meta.id,
            file,
            meta.origin.as_str(),
            meta.version,
            now_rfc3339()
        ],
    )?;
    Ok(())
}

pub fn exists(db: &UserDb, id: &str) -> Result<bool> {
    Ok(db
        .conn()
        .query_row("SELECT 1 FROM dictionaries WHERE id = ?1", [id], |_| Ok(()))
        .optional()?
        .is_some())
}

fn load(paths: &Paths, row: Row) -> Result<InstalledDict> {
    let dict = Ogdict::open(&paths.dictionaries_dir().join(&row.file))?;
    Ok(InstalledDict {
        id: row.id,
        file: row.file,
        origin: row.origin,
        version: row.version,
        enabled: row.enabled,
        position: row.position,
        installed_at: row.installed_at,
        meta: dict.meta().clone(),
    })
}

pub fn get(db: &UserDb, paths: &Paths, id: &str) -> Result<InstalledDict> {
    let row = rows(db)?
        .into_iter()
        .find(|r| r.id == id)
        .ok_or_else(|| CoreError::NotFound(format!("dictionary '{id}' is not installed")))?;
    load(paths, row)
}

/// Result of [`list`]: installed dictionaries in order, plus ids whose file
/// was missing (those rows are removed from the registry).
#[derive(Debug, Default)]
pub struct Listing {
    pub dictionaries: Vec<InstalledDict>,
    pub pruned: Vec<String>,
}

pub fn list(db: &UserDb, paths: &Paths) -> Result<Listing> {
    let mut out = Listing::default();
    for row in rows(db)? {
        if !file_exists(paths, &row.file) {
            db.conn()
                .execute("DELETE FROM dictionaries WHERE id = ?1", [&row.id])?;
            out.pruned.push(row.id);
            continue;
        }
        out.dictionaries.push(load(paths, row)?);
    }
    Ok(out)
}

fn file_exists(paths: &Paths, file: &str) -> bool {
    Path::new(&paths.dictionaries_dir().join(file)).is_file()
}

/// Opens enabled dictionaries in registry order. Missing files are pruned
/// (see [`list`]); `filter` restricts to the given ids when non-empty. Thesauri are
/// left out: lookup, spelling and explanations use dictionaries only
/// (specs/009-phrase-finder data-model.md §3).
pub fn open_enabled(db: &UserDb, paths: &Paths, filter: &[String]) -> Result<Vec<OpenDict>> {
    open_enabled_kind(db, paths, filter, DictKind::Dictionary)
}

/// Like [`open_enabled`], for files of `kind` (e.g. the thesauri of the phrase finder).
pub fn open_enabled_kind(
    db: &UserDb,
    paths: &Paths,
    filter: &[String],
    kind: DictKind,
) -> Result<Vec<OpenDict>> {
    let listing = list(db, paths)?;
    let mut out = Vec::new();
    for d in listing.dictionaries {
        if !d.enabled || d.meta.kind != kind || (!filter.is_empty() && !filter.contains(&d.id)) {
            continue;
        }
        let dict = Ogdict::open(&paths.dictionaries_dir().join(&d.file))?;
        out.push(OpenDict {
            id: d.id,
            name: d.meta.name,
            dict,
        });
    }
    Ok(out)
}

/// Enables or disables a dictionary (Dictionaries.enabled).
pub fn set_enabled(db: &UserDb, id: &str, enabled: bool) -> Result<()> {
    let n = db.conn().execute(
        "UPDATE dictionaries SET enabled = ?2 WHERE id = ?1",
        params![id, enabled],
    )?;
    if n == 0 {
        return Err(not_installed(id));
    }
    Ok(())
}

/// Moves a dictionary to `position` (0-based, clamped to the end) and
/// renumbers Dictionaries.position as 0..n without gaps or duplicates.
pub fn move_to(db: &UserDb, id: &str, position: usize) -> Result<()> {
    let mut ids: Vec<String> = rows(db)?.into_iter().map(|r| r.id).collect();
    let from = ids
        .iter()
        .position(|x| x == id)
        .ok_or_else(|| not_installed(id))?;
    let moved = ids.remove(from);
    ids.insert(position.min(ids.len()), moved);

    let tx = db.conn().unchecked_transaction()?;
    // Two passes keep the UNIQUE(position) constraint satisfied throughout.
    tx.execute("UPDATE dictionaries SET position = -1 - position", [])?;
    for (pos, id) in ids.iter().enumerate() {
        tx.execute(
            "UPDATE dictionaries SET position = ?2 WHERE id = ?1",
            params![id, pos as i64],
        )?;
    }
    tx.commit()?;
    Ok(())
}

/// Removes a dictionary: its registry row, then its file. Positions of the
/// remaining dictionaries are renumbered without gaps.
pub fn remove(db: &UserDb, paths: &Paths, id: &str) -> Result<()> {
    let row = rows(db)?
        .into_iter()
        .find(|r| r.id == id)
        .ok_or_else(|| not_installed(id))?;
    db.conn()
        .execute("DELETE FROM dictionaries WHERE id = ?1", [id])?;
    let path = paths.dictionaries_dir().join(&row.file);
    match std::fs::remove_file(&path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(CoreError::Io { path, source: e }),
    }
    if let Some(first) = rows(db)?.first() {
        let first = first.id.clone();
        move_to(db, &first, 0)?;
    }
    Ok(())
}

/// Full information about one installed dictionary, including license,
/// attribution and source URL from its metadata (FR-012).
pub fn info(db: &UserDb, paths: &Paths, id: &str) -> Result<InstalledDict> {
    get(db, paths, id)
}

fn not_installed(id: &str) -> CoreError {
    CoreError::NotFound(format!("dictionary '{id}' is not installed"))
}
