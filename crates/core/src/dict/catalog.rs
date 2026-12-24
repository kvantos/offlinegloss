//! Curated dictionary catalog: model, validation, offline cache and per-item
//! status (data-model.md §4, contracts/catalog.schema.json).

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::ogdict::{DictKind, is_valid_id};
use super::registry::InstalledDict;
use crate::lang::Lang;
use crate::paths::Paths;
use crate::userdata::db::now_rfc3339;
use crate::{CoreError, Result};

pub const CATALOG_FORMAT: u32 = 1;

/// One downloadable dictionary (contracts/catalog.schema.json `item`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CatalogItem {
    pub id: String,
    /// `dictionary` when absent (specs/009-phrase-finder contracts/catalog.md). Not written
    /// for dictionaries, so catalogs of older builds stay unchanged.
    #[serde(default, skip_serializing_if = "DictKind::is_dictionary")]
    pub kind: DictKind,
    pub name: String,
    pub version: String,
    pub source_langs: Vec<Lang>,
    pub target_langs: Vec<Lang>,
    pub entries: u64,
    /// Bytes of the compressed `.ogdict.zst` download.
    pub download_size: u64,
    /// Bytes of the decompressed `.ogdict`.
    pub installed_size: u64,
    /// SHA-256 of the downloaded (compressed) file, lowercase hex.
    pub sha256: String,
    pub url: String,
    pub license: String,
    pub attribution: String,
    pub source_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Catalog {
    pub format: u32,
    pub generated_at: String,
    pub dictionaries: Vec<CatalogItem>,
}

/// `https://` everywhere; plain `http://` only for loopback hosts, so a local
/// test or mirror server can be used (contracts/catalog.schema.json).
pub fn is_allowed_url(url: &str) -> bool {
    if url.starts_with("https://") && url.len() > "https://".len() {
        return true;
    }
    ["http://127.0.0.1", "http://localhost", "http://[::1]"]
        .iter()
        .any(|p| {
            url.strip_prefix(p)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with([':', '/']))
        })
}

fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl CatalogItem {
    /// Checks every constraint of the catalog schema for this item.
    pub fn validate(&self) -> std::result::Result<(), String> {
        let fail = |m: &str| Err(format!("catalog item '{}': {m}", self.id));
        if !is_valid_id(&self.id) {
            return fail("id must match [a-z0-9-]{2,64}");
        }
        for (field, value) in [
            ("name", &self.name),
            ("version", &self.version),
            ("license", &self.license),
            ("attribution", &self.attribution),
            ("source_url", &self.source_url),
        ] {
            if value.trim().is_empty() {
                return fail(&format!("{field} must not be empty"));
            }
        }
        if self.source_langs.is_empty() || self.target_langs.is_empty() {
            return fail("source_langs and target_langs must not be empty");
        }
        if self.entries < 1 || self.download_size < 1 || self.installed_size < 1 {
            return fail("entries, download_size and installed_size must be at least 1");
        }
        if !is_sha256_hex(&self.sha256) {
            return fail("sha256 must be 64 lowercase hex characters");
        }
        if !is_allowed_url(&self.url) {
            return fail("url must use https://");
        }
        Ok(())
    }

    /// File name of the in-progress download in `dictionaries/.partial/`.
    pub fn part_file_name(&self) -> String {
        format!("{}-{}.ogdict.zst.part", self.id, self.version)
    }

    pub fn part_path(&self, paths: &Paths) -> PathBuf {
        paths.partial_dir().join(self.part_file_name())
    }
}

impl Catalog {
    /// Parses and validates a catalog document. Any invalid item rejects the
    /// whole catalog, so a broken publish is noticed instead of half-used.
    pub fn parse(json: &str) -> Result<Self> {
        let catalog: Catalog = serde_json::from_str(json)
            .map_err(|e| CoreError::invalid("catalog.json", e.to_string()))?;
        if catalog.format != CATALOG_FORMAT {
            return Err(CoreError::invalid(
                "catalog.json",
                format!("unsupported catalog format {}", catalog.format),
            ));
        }
        let mut seen = std::collections::HashSet::new();
        for item in &catalog.dictionaries {
            item.validate()
                .map_err(|m| CoreError::invalid("catalog.json", m))?;
            if !seen.insert(item.id.as_str()) {
                return Err(CoreError::invalid(
                    "catalog.json",
                    format!("duplicate catalog item '{}'", item.id),
                ));
            }
        }
        Ok(catalog)
    }

    pub fn get(&self, id: &str) -> Option<&CatalogItem> {
        self.dictionaries.iter().find(|d| d.id == id)
    }
}

/// Install status of a catalog item (contracts/cli.md `dict catalog`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemStatus {
    NotInstalled,
    Partial,
    Installed,
    UpdateAvailable,
}

/// Status of `item` given the installed dictionaries and leftover downloads.
pub fn status(item: &CatalogItem, installed: &[InstalledDict], paths: &Paths) -> ItemStatus {
    match installed.iter().find(|d| d.id == item.id) {
        Some(d) if d.version == item.version => ItemStatus::Installed,
        Some(d) if d.origin == "catalog" => ItemStatus::UpdateAvailable,
        // Same id imported from StarDict: not ours to update.
        Some(_) => ItemStatus::Installed,
        None if item.part_path(paths).exists() => ItemStatus::Partial,
        None => ItemStatus::NotInstalled,
    }
}

/// The last successfully fetched catalog, for offline listing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CachedCatalog {
    pub url: String,
    pub fetched_at: String,
    pub catalog: Catalog,
}

impl CachedCatalog {
    /// Whether the cache came from `url` and is younger than `max_age`.
    pub fn is_fresh(&self, url: &str, max_age: std::time::Duration) -> bool {
        use time::format_description::well_known::Rfc3339;
        let Ok(at) = time::OffsetDateTime::parse(&self.fetched_at, &Rfc3339) else {
            return false;
        };
        self.url == url && (time::OffsetDateTime::now_utc() - at) < max_age
    }
}

pub fn save_cache(paths: &Paths, url: &str, catalog: &Catalog) -> Result<CachedCatalog> {
    let cached = CachedCatalog {
        url: url.to_owned(),
        fetched_at: now_rfc3339(),
        catalog: catalog.clone(),
    };
    let path = paths.catalog_cache();
    let tmp = path.with_extension("json.tmp");
    let text = serde_json::to_string_pretty(&cached).expect("catalog is serializable");
    fs::write(&tmp, text).map_err(|e| CoreError::io(&tmp, e))?;
    fs::rename(&tmp, &path).map_err(|e| CoreError::io(&path, e))?;
    Ok(cached)
}

/// Loads the cached catalog; `None` if there is none (or it is unreadable,
/// in which case it is simply re-fetched next time).
pub fn load_cache(paths: &Paths) -> Option<CachedCatalog> {
    let text = fs::read_to_string(paths.catalog_cache()).ok()?;
    let cached: CachedCatalog = serde_json::from_str(&text).ok()?;
    // Re-validate: the cache file is outside our control once written.
    let json = serde_json::to_string(&cached.catalog).ok()?;
    Catalog::parse(&json).ok()?;
    Some(cached)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_rules() {
        assert!(is_allowed_url("https://github.com/x"));
        assert!(is_allowed_url("http://127.0.0.1:8080/a"));
        assert!(is_allowed_url("http://localhost/a"));
        assert!(!is_allowed_url("http://example.org/a"));
        assert!(!is_allowed_url("http://localhost.evil.org/a"));
        assert!(!is_allowed_url("ftp://x"));
        assert!(!is_allowed_url("https://"));
    }
}
