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
    mut meta: ModelMeta,
    file_size: u64,
) -> InstalledModel {
    // The catalog decides what a catalog model is (data-model.md §4).
    meta.kind = item.kind;
    meta.prompt_format = item.prompt_format;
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

/// Options of `model import`.
#[derive(Debug, Clone, Default)]
pub struct ImportOptions {
    /// Id to register under (default `file-<slug of the file name>`).
    pub id: Option<String>,
    /// Display name (default: GGUF `general.name`, else the file stem).
    pub name: Option<String>,
    /// Replace an imported model with the same id.
    pub replace: bool,
}

/// `file-<slug>` id for an imported file: lowercase ASCII letters and digits, other runs
/// become one `-` (data-model.md §2 Models.id).
pub fn import_id(file_stem: &str) -> String {
    let mut slug = String::new();
    for c in file_stem.chars() {
        if c.is_ascii_alphanumeric() || c == '.' {
            slug.push(c.to_ascii_lowercase());
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_matches(['-', '.']);
    let mut id = format!("file-{}", if slug.is_empty() { "model" } else { slug });
    id.truncate(64);
    id.trim_end_matches(['-', '.']).to_owned()
}

/// `model import` (desktop only, FR-005): checks the file is a usable GGUF, registers it by
/// absolute path without copying or changing it, and makes it active if no model is.
pub fn import(
    db: &UserDb,
    config_file: &Path,
    file: &Path,
    opts: &ImportOptions,
) -> Result<super::install::InstallOutcome> {
    if cfg!(target_os = "android") {
        return Err(CoreError::InvalidInput(
            "importing model files is not supported on Android; install models from the \
             catalog"
                .into(),
        ));
    }
    let path = std::fs::canonicalize(file)
        .map_err(|e| CoreError::invalid(file, format!("cannot open the file: {e}")))?;
    let md = std::fs::metadata(&path).map_err(|e| CoreError::invalid(&path, e.to_string()))?;
    if !md.is_file() {
        return Err(CoreError::invalid(&path, "not a file"));
    }
    let info = gguf::read(&path)?;
    info.validate(&path)?;

    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("model");
    let id = match &opts.id {
        Some(id) if super::catalog::is_valid_model_id(id) => id.clone(),
        Some(id) => {
            return Err(CoreError::InvalidInput(format!(
                "invalid model id '{id}': use 2–64 lowercase letters, digits, '.' or '-'"
            )));
        }
        None => import_id(stem),
    };
    if let Some(existing) = get(db, &id)? {
        if existing.origin == ModelOrigin::Catalog {
            return Err(CoreError::Conflict(format!(
                "'{id}' is a catalog model; choose another id with --id"
            )));
        }
        if !opts.replace {
            return Err(CoreError::Conflict(format!(
                "model '{id}' is already installed; use --replace to replace it or --id to \
                 choose another id"
            )));
        }
    }
    let mtime = md
        .modified()
        .ok()
        .map(time::OffsetDateTime::from)
        .map_or_else(|| "unknown".to_owned(), |t| t.date().to_string());
    let name = opts
        .name
        .clone()
        .or(info.name.clone())
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| stem.to_owned());
    let row = InstalledModel {
        id: id.clone(),
        origin: ModelOrigin::File,
        path: path.to_string_lossy().into_owned(),
        name,
        version: format!("file-{mtime}"),
        file_size: md.len(),
        sha256: None,
        meta: info.meta,
        installed_at: now_rfc3339(),
    };
    upsert(db, &row)?;
    let settings = Settings::load(config_file)?;
    let became_active = active(db, &settings)?.is_none();
    if became_active {
        set_active(config_file, Some(&id))?;
    }
    Ok(super::install::InstallOutcome {
        model: row,
        became_active,
    })
}

/// `model remove`: deletes a catalog model's file (and partial downloads) but only
/// unregisters an imported one; clears `model.active` if it named this model.
pub fn remove(db: &UserDb, paths: &Paths, config_file: &Path, id: &str) -> Result<InstalledModel> {
    let m = get(db, id)?.ok_or_else(|| {
        CoreError::NotFound(format!(
            "model '{id}' is not installed (see `offlinegloss model list`)"
        ))
    })?;
    if m.origin == ModelOrigin::Catalog {
        let path = m.file_path(paths);
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(CoreError::invalid(&path, format!("cannot delete: {e}"))),
        }
        if let Ok(dir) = std::fs::read_dir(paths.models_partial_dir()) {
            let prefix = format!("{id}-");
            for entry in dir.flatten() {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                // `<id>-<version>.gguf.part`; versions start with a digit, so the partial
                // download of a longer id (`<id>-q4km-…`) is not touched.
                let ours = name
                    .strip_prefix(&prefix)
                    .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()));
                if ours && name.ends_with(".gguf.part") {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
    }
    db.conn()
        .execute("DELETE FROM models WHERE id = ?1", params![id])?;
    if Settings::load(config_file)?.model.active.as_deref() == Some(id) {
        set_active(config_file, None)?;
    }
    Ok(m)
}
