//! Curated model catalog (data-model.md §1, contracts/models-catalog.schema.json): types,
//! validation, the built-in copy, the fetched cache and per-model status.

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use super::registry::InstalledModel;
use crate::dict::catalog::is_allowed_url;
use crate::lang::Lang;
use crate::paths::Paths;
use crate::sysmem::DeviceClass;
use crate::userdata::db::now_rfc3339;
use crate::{CoreError, Result};

pub const MODEL_CATALOG_FORMAT: u32 = 1;

/// The catalog compiled into this build (research R6).
const BUILTIN: &str = include_str!("models.json");

/// One downloadable model (data-model.md §1 CatalogModel).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogModel {
    pub id: String,
    pub name: String,
    pub family: String,
    pub params_b: f64,
    pub version: String,
    /// Bytes of the `.gguf` file.
    pub file_size: u64,
    pub sha256: String,
    pub url: String,
    /// Bytes needed at the default context of its device class (research R4).
    pub mem_required: u64,
    /// First entry = the model's main device class.
    pub recommended_for: Vec<DeviceClass>,
    pub langs: Vec<Lang>,
    pub license: String,
    pub attribution: String,
    pub source_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub default: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelCatalog {
    pub format: u32,
    pub generated_at: String,
    pub models: Vec<CatalogModel>,
}

/// Model ids: `[a-z0-9.-]{2,64}`.
pub fn is_valid_model_id(id: &str) -> bool {
    (2..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-')
}

fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Hugging Face downloads must name an immutable commit:
/// `https://huggingface.co/<owner>/<repo>/resolve/<40 hex>/<file>`.
pub fn is_pinned_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://huggingface.co/") else {
        // Other hosts (a loopback test server, a mirror) are not checked here.
        return true;
    };
    let parts: Vec<&str> = rest.split('/').collect();
    parts.len() >= 5
        && parts[2] == "resolve"
        && parts[3].len() == 40
        && parts[3].bytes().all(|b| b.is_ascii_hexdigit())
        && !parts[4].is_empty()
}

impl CatalogModel {
    /// Checks the schema rules for this entry.
    pub fn validate(&self) -> std::result::Result<(), String> {
        let fail = |m: &str| Err(format!("model '{}': {m}", self.id));
        if !is_valid_model_id(&self.id) {
            return fail("id must match [a-z0-9.-]{2,64}");
        }
        for (field, value) in [
            ("name", &self.name),
            ("family", &self.family),
            ("version", &self.version),
            ("license", &self.license),
            ("attribution", &self.attribution),
            ("source_url", &self.source_url),
        ] {
            if value.trim().is_empty() {
                return fail(&format!("{field} must not be empty"));
            }
        }
        if self.params_b <= 0.0 {
            return fail("params_b must be positive");
        }
        if self.file_size < 1 || self.mem_required < 1 {
            return fail("file_size and mem_required must be at least 1");
        }
        if !is_sha256_hex(&self.sha256) {
            return fail("sha256 must be 64 lowercase hex characters");
        }
        if !is_allowed_url(&self.url) {
            return fail("url must use https://");
        }
        if !is_pinned_url(&self.url) {
            return fail("Hugging Face url must be pinned to a commit (/resolve/<commit>/)");
        }
        if self.recommended_for.is_empty() || self.langs.is_empty() {
            return fail("recommended_for and langs must not be empty");
        }
        let mut seen = Vec::new();
        for c in &self.recommended_for {
            if seen.contains(c) {
                return fail("recommended_for has duplicates");
            }
            seen.push(*c);
        }
        Ok(())
    }

    /// The model's main device class (first `recommended_for` entry).
    pub fn main_class(&self) -> DeviceClass {
        self.recommended_for[0]
    }

    /// FR-003: for this device class and fits comfortably (≤ 60 % of total RAM).
    pub fn is_recommended(&self, class: DeviceClass, total_ram: u64) -> bool {
        self.recommended_for.contains(&class) && self.mem_required as f64 <= 0.6 * total_ram as f64
    }

    /// Installed file name in `models/`.
    pub fn file_name(&self) -> String {
        format!("{}.gguf", self.id)
    }

    /// In-progress download; the version is part of the name so an update never resumes
    /// the bytes of another version.
    pub fn part_path(&self, paths: &Paths) -> PathBuf {
        paths
            .models_partial_dir()
            .join(format!("{}-{}.gguf.part", self.id, self.version))
    }
}

impl ModelCatalog {
    /// Parses and validates a catalog; any invalid entry rejects the whole catalog.
    pub fn parse(json: &str) -> Result<Self> {
        let c: ModelCatalog = serde_json::from_str(json)
            .map_err(|e| CoreError::invalid("models.json", e.to_string()))?;
        if c.format != MODEL_CATALOG_FORMAT {
            return Err(CoreError::invalid(
                "models.json",
                format!("unsupported model catalog format {}", c.format),
            ));
        }
        OffsetDateTime::parse(&c.generated_at, &Rfc3339)
            .map_err(|_| CoreError::invalid("models.json", "generated_at must be RFC 3339"))?;
        let mut ids = std::collections::HashSet::new();
        let mut defaults = std::collections::HashSet::new();
        for m in &c.models {
            m.validate()
                .map_err(|e| CoreError::invalid("models.json", e))?;
            if !ids.insert(m.id.as_str()) {
                return Err(CoreError::invalid(
                    "models.json",
                    format!("duplicate model '{}'", m.id),
                ));
            }
            if m.default && !defaults.insert(m.main_class()) {
                return Err(CoreError::invalid(
                    "models.json",
                    format!(
                        "more than one default model for {}",
                        m.main_class().as_str()
                    ),
                ));
            }
        }
        Ok(c)
    }

    /// The catalog compiled into this build.
    pub fn builtin() -> Self {
        Self::parse(BUILTIN).expect("built-in models.json is valid (tested)")
    }

    pub fn get(&self, id: &str) -> Option<&CatalogModel> {
        self.models.iter().find(|m| m.id == id)
    }

    /// The recommended first choice for `class`.
    pub fn default_for(&self, class: DeviceClass) -> Option<&CatalogModel> {
        self.models
            .iter()
            .find(|m| m.default && m.main_class() == class)
    }

    fn generated(&self) -> Option<OffsetDateTime> {
        OffsetDateTime::parse(&self.generated_at, &Rfc3339).ok()
    }

    /// Whether this catalog is newer than `other` (by `generated_at`).
    pub fn is_newer_than(&self, other: &ModelCatalog) -> bool {
        match (self.generated(), other.generated()) {
            (Some(a), Some(b)) => a > b,
            _ => false,
        }
    }
}

/// Install status of a catalog model (contracts/cli.md `model catalog`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CatalogStatus {
    NotInstalled,
    Partial,
    Installed,
    UpdateAvailable,
}

pub fn status(m: &CatalogModel, installed: &[InstalledModel], paths: &Paths) -> CatalogStatus {
    use super::registry::ModelOrigin;
    match installed.iter().find(|i| i.id == m.id) {
        Some(i) if i.origin == ModelOrigin::Catalog && i.version != m.version => {
            CatalogStatus::UpdateAvailable
        }
        Some(_) => CatalogStatus::Installed,
        None if m.part_path(paths).exists() => CatalogStatus::Partial,
        None => CatalogStatus::NotInstalled,
    }
}

/// A fetched catalog kept for offline use.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CachedModelCatalog {
    pub url: String,
    pub fetched_at: String,
    pub catalog: ModelCatalog,
}

pub fn save_cache(paths: &Paths, url: &str, catalog: &ModelCatalog) -> Result<CachedModelCatalog> {
    let cached = CachedModelCatalog {
        url: url.to_owned(),
        fetched_at: now_rfc3339(),
        catalog: catalog.clone(),
    };
    let path = paths.model_catalog_cache();
    let tmp = path.with_extension("json.tmp");
    let text = serde_json::to_string_pretty(&cached).expect("catalog is serializable");
    fs::write(&tmp, text).map_err(|e| CoreError::io(&tmp, e))?;
    fs::rename(&tmp, &path).map_err(|e| CoreError::io(&path, e))?;
    Ok(cached)
}

/// The cached catalog, re-validated; `None` if missing or unreadable.
pub fn load_cache(paths: &Paths) -> Option<CachedModelCatalog> {
    let text = fs::read_to_string(paths.model_catalog_cache()).ok()?;
    let cached: CachedModelCatalog = serde_json::from_str(&text).ok()?;
    let json = serde_json::to_string(&cached.catalog).ok()?;
    ModelCatalog::parse(&json).ok()?;
    Some(cached)
}

/// The catalog to use: the cached published copy if it is newer than the built-in one,
/// otherwise the built-in one (research R6). Never touches the network.
pub fn effective(paths: &Paths) -> ModelCatalog {
    let builtin = ModelCatalog::builtin();
    match load_cache(paths) {
        Some(c) if c.catalog.is_newer_than(&builtin) => c.catalog,
        _ => builtin,
    }
}
