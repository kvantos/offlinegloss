//! Installed models (`user.db` table `models`, data-model.md §2) and the active model
//! (config `model.active`, §3).

use std::path::{Path, PathBuf};

use rusqlite::{OptionalExtension, params};
use serde::Serialize;

use super::catalog::ModelCatalog;
use super::gguf::{self, ModelMeta};
use crate::paths::Paths;
use crate::settings::Settings;
use crate::userdata::db::{UserDb, now_rfc3339};
use crate::{CoreError, Result};

/// Where an installed model came from (data-model.md §2 Models.origin).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ModelOrigin {
    Catalog,
    File,
}

impl ModelOrigin {
    pub fn as_str(self) -> &'static str {
        match self {
            ModelOrigin::Catalog => "catalog",
            ModelOrigin::File => "file",
        }
    }

    fn parse(s: &str) -> rusqlite::Result<Self> {
        match s {
            "catalog" => Ok(ModelOrigin::Catalog),
            "file" => Ok(ModelOrigin::File),
            other => Err(rusqlite::Error::FromSqlConversionFailure(
                0,
                rusqlite::types::Type::Text,
                format!("unknown model origin {other}").into(),
            )),
        }
    }
}

/// A row of `models` (data-model.md §2 Models.*).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct InstalledModel {
    pub id: String,
    pub origin: ModelOrigin,
    /// Catalog: file name relative to `<data>/models`; file: absolute path.
    pub path: String,
    pub name: String,
    pub version: String,
    pub file_size: u64,
    pub sha256: Option<String>,
    pub meta: ModelMeta,
    pub installed_at: String,
}

impl InstalledModel {
    pub fn file_path(&self, paths: &Paths) -> PathBuf {
        match self.origin {
            ModelOrigin::Catalog => paths.models_dir().join(&self.path),
            ModelOrigin::File => PathBuf::from(&self.path),
        }
    }
}

/// Computed status (data-model.md §2): never stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelStatus {
    Ready,
    /// File missing, size changed or header unreadable; the reason is for messages.
    Broken(String),
    UpdateAvailable,
}

impl ModelStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            ModelStatus::Ready => "ready",
            ModelStatus::Broken(_) => "broken",
            ModelStatus::UpdateAvailable => "update_available",
        }
    }
}

const COLUMNS: &str = "id, origin, path, name, version, file_size, sha256, meta, installed_at";

fn from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<InstalledModel> {
    let meta: String = r.get(7)?;
    Ok(InstalledModel {
        id: r.get(0)?,
        origin: ModelOrigin::parse(&r.get::<_, String>(1)?)?,
        path: r.get(2)?,
        name: r.get(3)?,
        version: r.get(4)?,
        file_size: r.get::<_, i64>(5)? as u64,
        sha256: r.get(6)?,
        meta: serde_json::from_str(&meta).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(7, rusqlite::types::Type::Text, e.into())
        })?,
        installed_at: r.get(8)?,
    })
}

/// All installed models, by id.
pub fn list(db: &UserDb) -> Result<Vec<InstalledModel>> {
    let mut stmt = db
        .conn()
        .prepare(&format!("SELECT {COLUMNS} FROM models ORDER BY id"))?;
    let rows = stmt.query_map([], from_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn get(db: &UserDb, id: &str) -> Result<Option<InstalledModel>> {
    Ok(db
        .conn()
        .query_row(
            &format!("SELECT {COLUMNS} FROM models WHERE id = ?1"),
            [id],
            from_row,
        )
        .optional()?)
}

/// Inserts or replaces a row.
pub fn upsert(db: &UserDb, m: &InstalledModel) -> Result<()> {
    db.conn().execute(
        &format!(
            "INSERT OR REPLACE INTO models ({COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)"
        ),
        params![
            m.id,
            m.origin.as_str(),
            m.path,
            m.name,
            m.version,
            m.file_size as i64,
            m.sha256,
            serde_json::to_string(&m.meta).expect("meta is serializable"),
            m.installed_at,
        ],
    )?;
    Ok(())
}

/// Status of an installed model. `catalog` decides `update_available` for catalog models.
pub fn status(m: &InstalledModel, paths: &Paths, catalog: Option<&ModelCatalog>) -> ModelStatus {
    let path = m.file_path(paths);
    match std::fs::metadata(&path) {
        Err(_) => return ModelStatus::Broken(format!("file {} is missing", path.display())),
        Ok(md) if md.len() != m.file_size => {
            return ModelStatus::Broken(format!(
                "file {} changed size ({} bytes, expected {})",
                path.display(),
                md.len(),
                m.file_size
            ));
        }
        Ok(_) => {}
    }
    if m.origin == ModelOrigin::Catalog {
        if let Some(c) = catalog.and_then(|c| c.get(&m.id)) {
            if c.version != m.version {
                return ModelStatus::UpdateAvailable;
            }
        }
    }
    ModelStatus::Ready
}

/// Reads the GGUF header again: a model that was `ready` by size can still be corrupt.
pub fn check_readable(m: &InstalledModel, paths: &Paths) -> Result<()> {
    let path = m.file_path(paths);
    if let ModelStatus::Broken(reason) = status(m, paths, None) {
        return Err(CoreError::invalid(&path, reason));
    }
    gguf::read(&path).map(|_| ())
}

/// The active model id (config `model.active`) if it is installed.
pub fn active(db: &UserDb, settings: &Settings) -> Result<Option<InstalledModel>> {
    match settings.model.active.as_deref() {
        Some(id) => get(db, id),
        None => Ok(None),
    }
}

/// Sets (or clears) `model.active` in `config.toml`, re-reading the file first so other
/// settings changed meanwhile are kept.
pub fn set_active(config_file: &Path, id: Option<&str>) -> Result<()> {
    let mut s = Settings::load(config_file)?;
    s.model.active = id.map(str::to_owned);
    s.save(config_file)
}

/// `model use`: the model must be installed and not broken.
pub fn use_model(
    db: &UserDb,
    paths: &Paths,
    config_file: &Path,
    id: &str,
) -> Result<InstalledModel> {
    let m = get(db, id)?.ok_or_else(|| {
        CoreError::NotFound(format!(
            "model '{id}' is not installed (see `offlinegloss model list`)"
        ))
    })?;
    if let ModelStatus::Broken(reason) = status(&m, paths, None) {
        return Err(CoreError::invalid(m.file_path(paths), reason));
    }
    set_active(config_file, Some(id))?;
    Ok(m)
}

/// Builds the registry row for a verified catalog download already in `models/`.
pub fn catalog_row(
    item: &super::catalog::CatalogModel,
    meta: ModelMeta,
    file_size: u64,
) -> InstalledModel {
    InstalledModel {
        id: item.id.clone(),
        origin: ModelOrigin::Catalog,
        path: item.file_name(),
        name: item.name.clone(),
        version: item.version.clone(),
        file_size,
        sha256: Some(item.sha256.clone()),
        meta,
        installed_at: now_rfc3339(),
    }
}
