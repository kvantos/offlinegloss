//! `sources.toml`: pinned upstream sources and the catalog dictionaries built
//! from them (research.md R1, R7).

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, bail};
use serde::{Deserialize, Serialize};

pub const HEADER: &str = "\
# Pinned upstream sources for the curated OfflineGloss catalog.
# `dictbuild pin` downloads the current upstream files and records their sha256
# and date here; `dictbuild build` refuses sources whose sha256 does not match.
# Commit this file with each catalog release so the build can be reproduced
# (upstream files are replaced in place, so keep the release's `src-*` mirror).
";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourcesFile {
    /// Directions with fewer entries are not published.
    #[serde(default = "default_min_entries")]
    pub min_entries: u64,
    pub sources: BTreeMap<String, Source>,
    pub dictionaries: Vec<Output>,
}

fn default_min_entries() -> u64 {
    1000
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Cedict,
    Wiktextract,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub format: Format,
    pub url: String,
    /// Copy of the pinned file (e.g. the release's `src-*` asset), tried when
    /// `url` no longer serves the pinned bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mirror_url: Option<String>,
    /// Lowercase hex SHA-256 of the pinned file; empty until `dictbuild pin`.
    #[serde(default)]
    pub sha256: String,
    /// Snapshot date `YYYY-MM-DD`; becomes Meta.version and Meta.built_at.
    #[serde(default)]
    pub date: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Output {
    pub id: String,
    pub name: String,
    pub source: String,
    /// wiktextract `lang_code` of the entries to take (wiktextract sources only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lang_code: Option<String>,
    pub source_langs: Vec<String>,
    pub target_langs: Vec<String>,
    pub license: String,
    pub attribution: String,
    pub source_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

impl Source {
    pub fn is_pinned(&self) -> bool {
        self.sha256.len() == 64 && !self.date.is_empty()
    }

    /// Catalog version derived from the snapshot date: `2026-10-01` → `2026.10.01`.
    pub fn version(&self) -> String {
        self.date.replace('-', ".")
    }

    /// Local cache file name: `<key>-<last URL segment>`.
    pub fn cache_name(&self, key: &str) -> String {
        let last = self.url.rsplit('/').next().unwrap_or("source");
        format!("{key}-{last}")
    }
}

impl SourcesFile {
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        let s: SourcesFile =
            toml::from_str(&text).with_context(|| format!("parsing {}", path.display()))?;
        s.check()?;
        Ok(s)
    }

    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        let body = toml::to_string_pretty(self)?;
        std::fs::write(path, format!("{HEADER}\n{body}"))
            .with_context(|| format!("writing {}", path.display()))
    }

    fn check(&self) -> anyhow::Result<()> {
        let mut ids = std::collections::HashSet::new();
        for d in &self.dictionaries {
            if !offlinegloss_core::dict::ogdict::is_valid_id(&d.id) || !ids.insert(&d.id) {
                bail!("invalid or duplicate dictionary id '{}'", d.id);
            }
            let Some(src) = self.sources.get(&d.source) else {
                bail!("dictionary '{}' uses unknown source '{}'", d.id, d.source);
            };
            if src.format == Format::Wiktextract && d.lang_code.is_none() {
                bail!("dictionary '{}' needs lang_code (wiktextract source)", d.id);
            }
        }
        Ok(())
    }

    pub fn source_of(&self, out: &Output) -> &Source {
        &self.sources[&out.source]
    }
}
