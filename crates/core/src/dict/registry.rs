//! Installed-dictionary registry in `user.db` (data-model.md §2 Dictionaries).

use std::path::Path;

use rusqlite::{OptionalExtension, params};
use serde::Serialize;

use super::ogdict::{self, DictMeta, Ogdict};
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
/// (see [`list`]); `filter` restricts to the given ids when non-empty.
pub fn open_enabled(db: &UserDb, paths: &Paths, filter: &[String]) -> Result<Vec<OpenDict>> {
    let listing = list(db, paths)?;
    let mut out = Vec::new();
    for d in listing.dictionaries {
        if !d.enabled || (!filter.is_empty() && !filter.contains(&d.id)) {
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
