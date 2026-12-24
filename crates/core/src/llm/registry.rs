//! Installed models (`user.db` table `models`, data-model.md §2) and the active model
//! (config `model.active`, §3).

use std::path::{Path, PathBuf};

use rusqlite::{OptionalExtension, params};
use serde::Serialize;

use super::catalog::ModelCatalog;
use super::gguf::{self, ModelMeta};
use super::{LlmError, ModelKind};
use crate::lang::Lang;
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
    if m.origin == ModelOrigin::Catalog
        && let Some(c) = catalog.and_then(|c| c.get(&m.id))
        && c.version != m.version
    {
        return ModelStatus::UpdateAvailable;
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

/// `model use`: the model must be installed and not broken. Same as [`use_model_for`]
/// with the model's default role.
pub fn use_model(
    db: &UserDb,
    paths: &Paths,
    config_file: &Path,
    id: &str,
) -> Result<InstalledModel> {
    use_model_for(db, paths, config_file, id, None).map(|(m, _)| m)
}

/// Roles `model use --for` assigns (specs/007-model-choices contracts/cli.md `model use`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum UseFor {
    Translate,
    Explain,
    Both,
}

/// `model use [--for]` (data-model.md §3 config translate.model, config model.active):
/// general models default to `both` (sets `model.active`, clears `translate.model`);
/// translation-only models can only be the translation model. Returns the role applied.
pub fn use_model_for(
    db: &UserDb,
    paths: &Paths,
    config_file: &Path,
    id: &str,
    role: Option<UseFor>,
) -> Result<(InstalledModel, UseFor)> {
    let m = get(db, id)?.ok_or_else(|| {
        CoreError::NotFound(format!(
            "model '{id}' is not installed (see `offlinegloss model list`)"
        ))
    })?;
    let general = m.meta.kind.is_general();
    let role = role.unwrap_or(if general {
        UseFor::Both
    } else {
        UseFor::Translate
    });
    if !general && role != UseFor::Translate {
        return Err(CoreError::InvalidInput(format!(
            "{id} is a translation-only model; it cannot explain words"
        )));
    }
    if let ModelStatus::Broken(reason) = status(&m, paths, None) {
        return Err(CoreError::invalid(m.file_path(paths), reason));
    }
    let mut s = Settings::load(config_file)?;
    match role {
        UseFor::Both => {
            s.model.active = Some(id.to_owned());
            s.translate.model = None;
        }
        UseFor::Explain => s.model.active = Some(id.to_owned()),
        UseFor::Translate => s.translate.model = Some(id.to_owned()),
    }
    s.save(config_file)?;
    Ok((m, role))
}

/// A newly installed or imported model takes its role if that role is free: the first
/// general model becomes `model.active` (002), the first translation-only model
/// `translate.model` (007). Returns (became active, became the translation model).
pub fn assign_first_role(
    db: &UserDb,
    config_file: &Path,
    m: &InstalledModel,
) -> Result<(bool, bool)> {
    let mut s = Settings::load(config_file)?;
    if m.meta.kind.is_general() {
        if active(db, &s)?.is_some() {
            return Ok((false, false));
        }
        s.model.active = Some(m.id.clone());
        s.save(config_file)?;
        return Ok((true, false));
    }
    let taken = match s.translate.model.as_deref() {
        Some(id) => get(db, id)?.is_some(),
        None => false,
    };
    if taken {
        return Ok((false, false));
    }
    s.translate.model = Some(m.id.clone());
    s.save(config_file)?;
    Ok((false, true))
}

/// The roles of `m` under `settings`: `explain` (the active model), `translate` (the
/// translation model, or the active one when none is set) and `lang:<l>` per language rule.
pub fn roles(m: &InstalledModel, settings: &Settings) -> Vec<String> {
    let mut r = Vec::new();
    if settings.model.active.as_deref() == Some(m.id.as_str()) {
        r.push("explain".to_owned());
    }
    // With no translation model, the general model also translates (data-model.md §3).
    let translates = match settings.translate.model.as_deref() {
        Some(t) => t == m.id,
        None => settings.model.active.as_deref() == Some(m.id.as_str()),
    };
    if translates {
        r.push("translate".to_owned());
    }
    for (l, id) in &settings.model.by_language {
        if *id == m.id {
            r.push(format!("lang:{l}"));
        }
    }
    r
}

/// Why a model was chosen for a request (data-model.md §3 `ModelChoice.reason`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChoiceReason {
    /// `--model`.
    Explicit,
    /// Config `translate.model`.
    Translate,
    /// Config `model.active`.
    Active,
    /// A rule in config `model.by_language` (FR-017).
    Lang(Lang),
}

impl ChoiceReason {
    pub fn as_str(self) -> &'static str {
        match self {
            ChoiceReason::Explicit => "explicit",
            ChoiceReason::Translate => "translate",
            ChoiceReason::Active => "active",
            ChoiceReason::Lang(Lang::Zh) => "lang:zh",
            ChoiceReason::Lang(Lang::En) => "lang:en",
            ChoiceReason::Lang(Lang::Ru) => "lang:ru",
        }
    }
}

/// The model for one request, why, and notes to show (fallbacks taken).
#[derive(Debug, Clone)]
pub struct ModelChoice {
    pub model: InstalledModel,
    pub reason: ChoiceReason,
    pub notes: Vec<String>,
}

/// How to install a model, for "needs a model" messages.
pub const INSTALL_HINT: &str =
    "run `offlinegloss model catalog` and `offlinegloss model install <ID>`";

fn not_installed(id: &str) -> CoreError {
    CoreError::NotFound(format!(
        "model '{id}' is not installed (see `offlinegloss model list`)"
    ))
}

fn broken_error(m: &InstalledModel, paths: &Paths, reason: &str) -> CoreError {
    CoreError::invalid_data(
        m.file_path(paths),
        format!(
            "model '{}' is broken: {reason}; reinstall it or choose another one with \
             `offlinegloss model use <ID>`",
            m.id
        ),
    )
}

/// A `--model` choice: installed and not broken.
fn explicit(db: &UserDb, paths: &Paths, id: &str) -> std::result::Result<InstalledModel, LlmError> {
    let m = get(db, id)?.ok_or_else(|| not_installed(id))?;
    if let ModelStatus::Broken(reason) = status(&m, paths, None) {
        return Err(broken_error(&m, paths, &reason).into());
    }
    Ok(m)
}

/// The installed, usable model `id`, or why not (`not installed` / `broken`).
fn usable(
    db: &UserDb,
    paths: &Paths,
    id: &str,
) -> Result<std::result::Result<InstalledModel, &'static str>> {
    Ok(match get(db, id)? {
        None => Err("not installed"),
        Some(m) if matches!(status(&m, paths, None), ModelStatus::Broken(_)) => Err("broken"),
        Some(m) => Ok(m),
    })
}

/// The general model (`model.active`) as the last step of a resolution.
fn active_choice(
    db: &UserDb,
    paths: &Paths,
    settings: &Settings,
    what: &str,
) -> std::result::Result<InstalledModel, LlmError> {
    let m = active(db, settings)?.ok_or_else(|| {
        LlmError::ModelNeeded(format!("{what} needs a language model: {INSTALL_HINT}."))
    })?;
    if let ModelStatus::Broken(reason) = status(&m, paths, None) {
        return Err(broken_error(&m, paths, &reason).into());
    }
    Ok(m)
}

/// Languages a catalog translation model lists; `None` (any) for imports and for models
/// the catalog no longer lists.
fn model_langs<'a>(m: &InstalledModel, catalog: &'a ModelCatalog) -> Option<&'a [Lang]> {
    if m.origin != ModelOrigin::Catalog {
        return None;
    }
    catalog.get(&m.id).map(|c| c.langs.as_slice())
}

/// The first of `from`, `to` that a translation model does not list.
fn missing_lang(
    m: &InstalledModel,
    catalog: &ModelCatalog,
    langs: [Option<Lang>; 2],
) -> Option<Lang> {
    if m.meta.kind.is_general() {
        return None;
    }
    let listed = model_langs(m, catalog)?;
    langs.into_iter().flatten().find(|l| !listed.contains(l))
}

/// The model for a translation (data-model.md §3): `--model` > rule for the source
/// language > rule for the target language > `translate.model` > `model.active`. A step
/// whose model is missing or broken, or a translation model that does not list a language
/// of the request, is skipped with a note; a `--model` that does not list it is a usage
/// error.
pub fn choose_translate(
    db: &UserDb,
    paths: &Paths,
    settings: &Settings,
    catalog: &ModelCatalog,
    explicit_id: Option<&str>,
    from: Option<Lang>,
    to: Option<Lang>,
) -> std::result::Result<ModelChoice, LlmError> {
    if let Some(id) = explicit_id {
        let m = explicit(db, paths, id)?;
        if let Some(l) = missing_lang(&m, catalog, [from, to]) {
            return Err(CoreError::InvalidInput(format!("'{id}' does not translate {l}")).into());
        }
        return Ok(ModelChoice {
            model: m,
            reason: ChoiceReason::Explicit,
            notes: Vec::new(),
        });
    }
    let mut steps: Vec<(ChoiceReason, &str, String)> = Vec::new();
    for lang in [from, to].into_iter().flatten() {
        if let Some(id) = settings.model.by_language.get(&lang)
            && !steps.iter().any(|(r, ..)| *r == ChoiceReason::Lang(lang))
        {
            steps.push((ChoiceReason::Lang(lang), id, format!("model for {lang}")));
        }
    }
    if let Some(id) = settings.translate.model.as_deref() {
        steps.push((ChoiceReason::Translate, id, "translation model".into()));
    }
    let mut skipped = Vec::new();
    let mut chosen = None;
    for (reason, id, what) in steps {
        match usable(db, paths, id)? {
            Ok(m) => match missing_lang(&m, catalog, [from, to]) {
                None => {
                    chosen = Some((m, reason));
                    break;
                }
                Some(l) => skipped.push(format!("'{id}' does not translate {l}")),
            },
            Err(st) => skipped.push(format!("{what} '{id}' is {st}")),
        }
    }
    let (m, reason) = match chosen {
        Some(c) => c,
        None => (
            active_choice(db, paths, settings, "Translation")?,
            ChoiceReason::Active,
        ),
    };
    let notes = skipped
        .into_iter()
        .map(|why| format!("{why}; using '{}'", m.id))
        .collect();
    Ok(ModelChoice {
        model: m,
        reason,
        notes,
    })
}

/// The message when only a translation-only model could explain (contracts/cli.md
/// `explain`).
pub const NEEDS_GENERAL_MODEL: &str = "AI explanation needs a general language model \
     (translation-only models cannot explain words): run `offlinegloss model catalog`.";

/// The model for an explanation (data-model.md §3): `--model` > rule for the word's
/// language, if it names a usable general model > `model.active`; it must be a general
/// model.
pub fn choose_explain(
    db: &UserDb,
    paths: &Paths,
    settings: &Settings,
    explicit_id: Option<&str>,
    word_lang: Option<Lang>,
) -> std::result::Result<ModelChoice, LlmError> {
    let what = ("AI explanation", NEEDS_GENERAL_MODEL);
    choose_general(db, paths, settings, explicit_id, word_lang, what)
}

/// The model for the AI writing check: chosen like the one for explaining an English word
/// (specs/008-writing-assistant FR-022).
pub fn choose_write(
    db: &UserDb,
    paths: &Paths,
    settings: &Settings,
    explicit_id: Option<&str>,
) -> std::result::Result<ModelChoice, LlmError> {
    let what = (
        "The AI writing check",
        "The AI writing check needs a general language model (translation-only models cannot \
         check texts): run `offlinegloss model catalog`.",
    );
    choose_general(db, paths, settings, explicit_id, Some(Lang::En), what)
}

/// The model for the phrase finder's model part: chosen like the one for explaining an
/// English word (specs/009-phrase-finder R7).
pub fn choose_phrase(
    db: &UserDb,
    paths: &Paths,
    settings: &Settings,
    explicit_id: Option<&str>,
) -> std::result::Result<ModelChoice, LlmError> {
    let what = (
        "Phrase search with the model",
        "Phrase search with the model needs a general language model (translation-only models \
         cannot find phrases): run `offlinegloss model catalog`.",
    );
    choose_general(db, paths, settings, explicit_id, Some(Lang::En), what)
}

/// `what`: the operation, and the message when there are only translation models.
fn choose_general(
    db: &UserDb,
    paths: &Paths,
    settings: &Settings,
    explicit_id: Option<&str>,
    word_lang: Option<Lang>,
    (what, needs_general): (&str, &str),
) -> std::result::Result<ModelChoice, LlmError> {
    let mut notes = Vec::new();
    let mut ruled = None;
    if explicit_id.is_none()
        && let Some((lang, id)) =
            word_lang.and_then(|l| settings.model.by_language.get(&l).map(|id| (l, id)))
    {
        match usable(db, paths, id)? {
            Ok(m) if m.meta.kind.is_general() => ruled = Some((m, ChoiceReason::Lang(lang))),
            Ok(_) => {}
            Err(st) => notes.push(format!("model for {lang} '{id}' is {st}")),
        }
    }
    let (m, reason) = match (explicit_id, ruled) {
        (Some(id), _) => (explicit(db, paths, id)?, ChoiceReason::Explicit),
        (None, Some(r)) => r,
        (None, None) => match active(db, settings)? {
            None if list(db)?.iter().any(|m| !m.meta.kind.is_general()) => {
                return Err(LlmError::ModelNeeded(needs_general.into()));
            }
            _ => (
                active_choice(db, paths, settings, what)?,
                ChoiceReason::Active,
            ),
        },
    };
    if m.meta.kind == ModelKind::Translation {
        return Err(LlmError::ModelNeeded(needs_general.into()));
    }
    let notes = notes
        .into_iter()
        .map(|why| format!("{why}; using '{}'", m.id))
        .collect();
    Ok(ModelChoice {
        model: m,
        reason,
        notes,
    })
}

/// `model use --lang <lang> [<id> | --clear]` (FR-017): sets or removes the rule; the model
/// must be installed and not broken. Returns the model of a new rule.
pub fn set_language_rule(
    db: &UserDb,
    paths: &Paths,
    config_file: &Path,
    lang: Lang,
    id: Option<&str>,
) -> Result<Option<InstalledModel>> {
    let mut s = Settings::load(config_file)?;
    let m = match id {
        Some(id) => {
            let m = get(db, id)?.ok_or_else(|| not_installed(id))?;
            if let ModelStatus::Broken(reason) = status(&m, paths, None) {
                return Err(CoreError::invalid(m.file_path(paths), reason));
            }
            s.model.by_language.insert(lang, id.to_owned());
            Some(m)
        }
        None => {
            s.model.by_language.remove(&lang);
            None
        }
    };
    s.save(config_file)?;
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
    let (became_active, became_translation) = assign_first_role(db, config_file, &row)?;
    Ok(super::install::InstallOutcome {
        model: row,
        became_active,
        became_translation,
    })
}

/// What `model remove` did.
#[derive(Debug, Clone)]
pub struct Removed {
    pub model: InstalledModel,
    /// Language rules that named the model and were removed (FR-017).
    pub rules: Vec<Lang>,
}

/// `model remove`: deletes a catalog model's file (and partial downloads) but only
/// unregisters an imported one; clears `model.active`, `translate.model` and language rules
/// that named this model.
pub fn remove(db: &UserDb, paths: &Paths, config_file: &Path, id: &str) -> Result<Removed> {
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
    let mut s = Settings::load(config_file)?;
    let mut changed = false;
    if s.model.active.as_deref() == Some(id) {
        s.model.active = None;
        changed = true;
    }
    if s.translate.model.as_deref() == Some(id) {
        s.translate.model = None;
        changed = true;
    }
    let rules: Vec<Lang> = s
        .model
        .by_language
        .iter()
        .filter(|(_, v)| v.as_str() == id)
        .map(|(l, _)| *l)
        .collect();
    for l in &rules {
        s.model.by_language.remove(l);
        changed = true;
    }
    if changed {
        s.save(config_file)?;
    }
    Ok(Removed { model: m, rules })
}
