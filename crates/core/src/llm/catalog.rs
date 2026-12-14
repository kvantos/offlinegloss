//! Curated model catalog (data-model.md §1, contracts/models-catalog.schema.json): types,
//! validation, the built-in copy, the fetched cache and per-model status.
//!
//! Feature 007 adds format 2 (`models-v2.json`, specs/007-model-choices data-model.md §1):
//! model kind, prompt format, speed figures and a quality note. Format 1 (`models.json`) is
//! still read, and is generated from format 2 for 002 binaries ([`format1_from_v2`],
//! research R9).

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use super::registry::InstalledModel;
use super::{ModelKind, PromptFormat};
use crate::dict::catalog::is_allowed_url;
use crate::lang::Lang;
use crate::paths::Paths;
use crate::sysmem::{DeviceClass, MachineClass};
use crate::userdata::db::now_rfc3339;
use crate::{CoreError, Result};

/// Current catalog format (`models-v2.json`).
pub const MODEL_CATALOG_FORMAT: u32 = 2;
/// The format 002 binaries read (`models.json`).
pub const MODEL_CATALOG_FORMAT_1: u32 = 1;

/// Fields a format-1 document must not contain (002 binaries reject unknown fields).
const FORMAT2_FIELDS: [&str; 5] = ["kind", "prompt_format", "speed", "ttft_ms", "note"];

/// Longest quality note, in characters (FR-020).
pub const MAX_NOTE_CHARS: usize = 160;

/// Memory an idle desktop uses besides the model (data-model.md §2 fit_ram).
pub const IDLE_DESKTOP_RESERVE: u64 = 5 << 29;

/// Words per token for English output (research R4).
pub const WORDS_PER_TOKEN: f64 = 0.75;

const GIB: u64 = 1 << 30;

/// Catalog memory tier (data-model.md §2, §6 SizeTier).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub enum SizeTier {
    #[serde(rename = "8GB")]
    Gb8,
    #[serde(rename = "16GB")]
    Gb16,
    #[serde(rename = ">16GB")]
    Above16,
}

impl SizeTier {
    pub fn for_fit(fit_ram: u64) -> Self {
        if fit_ram <= 8 * GIB {
            Self::Gb8
        } else if fit_ram <= 16 * GIB {
            Self::Gb16
        } else {
            Self::Above16
        }
    }

    /// JSON value.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Gb8 => "8GB",
            Self::Gb16 => "16GB",
            Self::Above16 => ">16GB",
        }
    }

    /// Table text.
    pub fn label(self) -> &'static str {
        match self {
            Self::Gb8 => "8 GB",
            Self::Gb16 => "16 GB",
            Self::Above16 => ">16 GB",
        }
    }
}

/// Speed on this machine (data-model.md §2, §6 SpeedClass).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SpeedClass {
    Fast,
    Usable,
    Slow,
}

impl SpeedClass {
    /// fast ≥ 8, usable 4–8, slow < 4 tokens/s.
    pub fn of(tokens_per_s: f64) -> Self {
        if tokens_per_s >= 8.0 {
            Self::Fast
        } else if tokens_per_s >= 4.0 {
            Self::Usable
        } else {
            Self::Slow
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fast => "fast",
            Self::Usable => "usable",
            Self::Slow => "slow",
        }
    }
}

/// A model's reference speed for this machine class.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct SpeedHere {
    pub class: SpeedClass,
    pub tokens_per_s: f64,
    pub words_per_s: f64,
    /// The figure is an estimate, not a measurement.
    pub estimated: bool,
}

/// The catalog compiled into this build (research R6; format 2 since 007).
const BUILTIN: &str = include_str!("models-v2.json");

/// Median generation speed in tokens/s from the full eval on the reference machines
/// (specs/007-model-choices data-model.md §1 CatalogModel.speed, research R4).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpeedRef {
    /// 4-core CPU-only laptop.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu: Option<f64>,
    /// Apple Silicon with 16 GB.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub apple: Option<f64>,
    /// The `apple` figure is derived, not measured.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub apple_estimated: bool,
}

/// Median first-token time in ms from the full eval (data-model.md §1 CatalogModel.ttft_ms).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TtftRef {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub apple: Option<u32>,
}

fn is_default<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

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
    /// Format 2: general (translate + explain) or translation-only.
    #[serde(default, skip_serializing_if = "is_default")]
    pub kind: ModelKind,
    /// Format 2: chat template or `<2xx>` language tag (encoder-decoder).
    #[serde(default, skip_serializing_if = "is_default")]
    pub prompt_format: PromptFormat,
    /// Format 2: speed figures for the reference machines.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed: Option<SpeedRef>,
    /// Format 2: first-token time for the reference machines.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ttft_ms: Option<TtftRef>,
    /// Format 2: one-line strength or known limit, shown on install and use (FR-020).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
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
        if self.kind == ModelKind::Translation {
            if self.prompt_format != PromptFormat::LangTag {
                return fail("a translation model needs prompt_format lang_tag");
            }
            if self.default {
                return fail("a translation model cannot be a default");
            }
        }
        if let Some(sp) = &self.speed {
            for v in [sp.cpu, sp.apple].into_iter().flatten() {
                if !(v.is_finite() && v > 0.0) {
                    return fail("speed figures must be positive");
                }
            }
        }
        if let Some(t) = &self.ttft_ms {
            if [t.cpu, t.apple].into_iter().flatten().any(|v| v < 1) {
                return fail("ttft_ms figures must be at least 1");
            }
        }
        if let Some(n) = &self.note {
            if n.trim().is_empty() || n.chars().count() > MAX_NOTE_CHARS {
                return fail(&format!("note must be 1–{MAX_NOTE_CHARS} characters"));
            }
        }
        Ok(())
    }

    /// The model's main device class (first `recommended_for` entry).
    pub fn main_class(&self) -> DeviceClass {
        self.recommended_for[0]
    }

    /// Total memory a machine needs so that, with an idle desktop using
    /// [`IDLE_DESKTOP_RESERVE`], the load-time check passes without a warning
    /// (data-model.md §2: `mem_required / 0.85 + 2.5 GiB`).
    pub fn fit_ram(&self) -> u64 {
        (self.mem_required as f64 / 0.85).ceil() as u64 + IDLE_DESKTOP_RESERVE
    }

    /// Memory tier shown in the catalog (data-model.md §2, §6 SizeTier).
    pub fn tier(&self) -> SizeTier {
        SizeTier::for_fit(self.fit_ram())
    }

    /// For this device class and its tier fits this machine (data-model.md §2 suitable).
    pub fn suitable(&self, class: DeviceClass, total_ram: u64) -> bool {
        self.recommended_for.contains(&class) && self.fit_ram() <= total_ram
    }

    /// The reference speed for `machine` (data-model.md §2, §6 SpeedRef); `None` without a
    /// figure for it.
    pub fn speed_here(&self, machine: MachineClass) -> Option<SpeedHere> {
        let s = self.speed.as_ref()?;
        let (tokens_per_s, estimated) = match machine {
            MachineClass::Cpu => (s.cpu?, false),
            MachineClass::Apple => (s.apple?, s.apple_estimated),
        };
        Some(SpeedHere {
            class: SpeedClass::of(tokens_per_s),
            tokens_per_s,
            words_per_s: (tokens_per_s * WORDS_PER_TOKEN * 10.0).round() / 10.0,
            estimated,
        })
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
    /// Parses and validates a catalog of format 1 or 2; any invalid entry rejects the whole
    /// catalog.
    pub fn parse(json: &str) -> Result<Self> {
        let raw: serde_json::Value = serde_json::from_str(json)
            .map_err(|e| CoreError::invalid("models.json", e.to_string()))?;
        let format = raw.get("format").and_then(serde_json::Value::as_u64);
        if format == Some(u64::from(MODEL_CATALOG_FORMAT_1)) {
            let uses_v2 = raw["models"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|m| FORMAT2_FIELDS.iter().any(|f| m.get(f).is_some()));
            if uses_v2 {
                return Err(CoreError::invalid(
                    "models.json",
                    "a format 1 catalog cannot use format 2 fields (kind, prompt_format, speed, \
                     ttft_ms, note)",
                ));
            }
        }
        let c: ModelCatalog = serde_json::from_value(raw)
            .map_err(|e| CoreError::invalid("models.json", e.to_string()))?;
        if c.format != MODEL_CATALOG_FORMAT && c.format != MODEL_CATALOG_FORMAT_1 {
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
        Self::parse(BUILTIN).expect("built-in models-v2.json is valid (tested)")
    }

    /// Pretty JSON with a trailing newline, as the published files are written.
    pub fn to_pretty_json(&self) -> String {
        let mut text = serde_json::to_string_pretty(self).expect("catalog is serializable");
        text.push('\n');
        text
    }

    pub fn get(&self, id: &str) -> Option<&CatalogModel> {
        self.models.iter().find(|m| m.id == id)
    }

    /// The ★ model for this machine (data-model.md §2 recommended): the default for `class`
    /// if suitable, else the first suitable general model in catalog order, else none.
    pub fn recommended(&self, class: DeviceClass, total_ram: u64) -> Option<&CatalogModel> {
        self.default_for(class)
            .filter(|m| m.suitable(class, total_ram))
            .or_else(|| {
                self.models
                    .iter()
                    .find(|m| m.kind.is_general() && m.suitable(class, total_ram))
            })
    }

    /// The smallest general model for `class` (for the no-fit note).
    pub fn smallest_general(&self, class: DeviceClass) -> Option<&CatalogModel> {
        self.models
            .iter()
            .filter(|m| m.kind.is_general() && m.recommended_for.contains(&class))
            .min_by_key(|m| m.mem_required)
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

/// The format-1 copy of a format-2 catalog for 002 binaries (research R9): general models
/// only, without the format-2 fields, same `generated_at`.
pub fn format1_from_v2(v2: &ModelCatalog) -> ModelCatalog {
    ModelCatalog {
        format: MODEL_CATALOG_FORMAT_1,
        generated_at: v2.generated_at.clone(),
        models: v2
            .models
            .iter()
            .filter(|m| m.kind == ModelKind::General)
            .map(|m| CatalogModel {
                kind: ModelKind::General,
                prompt_format: PromptFormat::Chat,
                speed: None,
                ttft_ms: None,
                note: None,
                ..m.clone()
            })
            .collect(),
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
