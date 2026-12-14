//! User settings stored in an optional `config.toml` (data-model.md §3).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::lang::Lang;
use crate::{CoreError, Result};

/// Model catalog published with the project's releases (specs/002-local-llm research R6);
/// format 2 since 007 (`models.json`, format 1, stays published for 002 binaries).
pub const DEFAULT_MODEL_CATALOG_URL: &str =
    "https://github.com/kvantos/offlinegloss/releases/download/models-latest/models-v2.json";

/// Catalog of the latest published dictionary release (see tools/dictbuild/README.md).
pub const DEFAULT_CATALOG_URL: &str =
    "https://github.com/kvantos/offlinegloss/releases/download/dicts-latest/catalog.json";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    /// Overrides the platform data directory.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data_dir: Option<PathBuf>,
    /// Overrides the default dictionary catalog location.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub catalog_url: Option<String>,
    pub history: HistorySettings,
    pub output: OutputSettings,
    pub model: ModelSettings,
    pub translate: TranslateSettings,
    pub explain: ExplainSettings,
}

/// `[model]` (specs/002-local-llm data-model.md §3).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ModelSettings {
    /// Installed model id used by translate/explain/eval; `None` = no active model.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active: Option<String>,
    /// Overrides the published model catalog location.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub catalog_url: Option<String>,
    /// Interactive sessions unload the model after this many idle seconds.
    pub idle_unload_secs: u64,
    /// CPU threads; 0 = physical cores (capped at 8).
    pub threads: u32,
    /// Context length in tokens; 0 = default for the device class.
    pub context: u32,
    /// Language rules: language → installed model id (specs/007-model-choices data-model.md
    /// §3 config model.by_language, FR-017).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub by_language: BTreeMap<Lang, String>,
}

impl Default for ModelSettings {
    fn default() -> Self {
        Self {
            active: None,
            catalog_url: None,
            idle_unload_secs: 300,
            threads: 0,
            context: 0,
            by_language: BTreeMap::new(),
        }
    }
}

impl ModelSettings {
    pub fn catalog_url(&self) -> &str {
        self.catalog_url
            .as_deref()
            .unwrap_or(DEFAULT_MODEL_CATALOG_URL)
    }
}

/// `[translate]`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TranslateSettings {
    /// Default target language.
    pub target: Lang,
    /// Installed model used for translations; `None` = `model.active` (specs/007-model-choices
    /// data-model.md §3 config translate.model, FR-008).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

impl Default for TranslateSettings {
    fn default() -> Self {
        Self {
            target: Lang::En,
            model: None,
        }
    }
}

/// `[explain]`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ExplainSettings {
    /// Language explanations are written in.
    pub lang: Lang,
}

impl Default for ExplainSettings {
    fn default() -> Self {
        Self { lang: Lang::En }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HistorySettings {
    pub enabled: bool,
}

impl Default for HistorySettings {
    fn default() -> Self {
        Self { enabled: true }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct OutputSettings {
    pub color: ColorMode,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ColorMode {
    #[default]
    Auto,
    Always,
    Never,
}

impl Settings {
    /// The configured catalog URL or [`DEFAULT_CATALOG_URL`].
    pub fn catalog_url(&self) -> &str {
        self.catalog_url.as_deref().unwrap_or(DEFAULT_CATALOG_URL)
    }

    /// Loads settings; a missing file yields defaults.
    pub fn load(path: &Path) -> Result<Self> {
        match fs::read_to_string(path) {
            Ok(text) => toml::from_str(&text)
                .map_err(|e| CoreError::Config(format!("{}: {e}", path.display()))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(CoreError::io(path, e)),
        }
    }

    /// Writes settings atomically (temp file + rename).
    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|e| CoreError::io(dir, e))?;
        }
        let text = toml::to_string_pretty(self)
            .map_err(|e| CoreError::Config(format!("cannot serialize settings: {e}")))?;
        let tmp = path.with_extension("toml.tmp");
        fs::write(&tmp, text).map_err(|e| CoreError::io(&tmp, e))?;
        fs::rename(&tmp, path).map_err(|e| CoreError::io(path, e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_gives_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let s = Settings::load(&dir.path().join("config.toml")).unwrap();
        assert!(s.history.enabled);
        assert_eq!(s.output.color, ColorMode::Auto);
        assert_eq!(s.data_dir, None);
    }

    #[test]
    fn round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub/config.toml");
        let s = Settings {
            catalog_url: Some("https://example.org/catalog.json".into()),
            history: HistorySettings { enabled: false },
            output: OutputSettings {
                color: ColorMode::Never,
            },
            ..Default::default()
        };
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path).unwrap(), s);
    }

    #[test]
    fn llm_defaults() {
        let s = Settings::default();
        assert_eq!(s.model.active, None);
        assert_eq!(s.model.idle_unload_secs, 300);
        assert_eq!(s.model.threads, 0);
        assert_eq!(s.model.context, 0);
        assert_eq!(s.model.catalog_url(), DEFAULT_MODEL_CATALOG_URL);
        assert_eq!(s.translate.target, Lang::En);
        assert_eq!(s.explain.lang, Lang::En);
    }

    #[test]
    fn llm_round_trip_and_partial_sections() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let mut s = Settings::default();
        s.model.active = Some("gemma-4-e2b-q4km".into());
        s.model.idle_unload_secs = 10;
        s.model.threads = 4;
        s.translate.target = Lang::Zh;
        s.explain.lang = Lang::Ru;
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path).unwrap(), s);

        fs::write(
            &path,
            "[model]\nactive = \"x\"\n[translate]\ntarget = \"ru\"\n",
        )
        .unwrap();
        let s = Settings::load(&path).unwrap();
        assert_eq!(s.model.active.as_deref(), Some("x"));
        assert_eq!(s.model.idle_unload_secs, 300);
        assert_eq!(s.translate.target, Lang::Ru);
        assert_eq!(s.explain.lang, Lang::En);
    }

    #[test]
    fn model_roles_default_to_empty() {
        let s = Settings::default();
        assert_eq!(s.translate.model, None);
        assert!(s.model.by_language.is_empty());
        // 002 config files (no new keys) still load.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, "[model]\nactive = \"x\"\n").unwrap();
        let s = Settings::load(&path).unwrap();
        assert_eq!(s.translate.model, None);
        assert!(s.model.by_language.is_empty());
    }

    #[test]
    fn model_roles_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let mut s = Settings::default();
        s.translate.model = Some("madlad400-3b-q4km".into());
        s.model
            .by_language
            .insert(Lang::Zh, "qwen3.5-4b-q4km".into());
        s.model
            .by_language
            .insert(Lang::Ru, "gemma-4-e2b-q4km".into());
        s.save(&path).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("[model.by_language]"), "{text}");
        assert_eq!(Settings::load(&path).unwrap(), s);

        fs::write(
            &path,
            "[translate]\nmodel = \"m\"\n[model.by_language]\nzh = \"q\"\n",
        )
        .unwrap();
        let s = Settings::load(&path).unwrap();
        assert_eq!(s.translate.model.as_deref(), Some("m"));
        assert_eq!(
            s.model.by_language.get(&Lang::Zh).map(String::as_str),
            Some("q")
        );
    }

    #[test]
    fn by_language_accepts_known_languages_only() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, "[model.by_language]\nde = \"q\"\n").unwrap();
        match Settings::load(&path) {
            Err(CoreError::Config(m)) => assert!(m.contains("de"), "{m}"),
            other => panic!("expected a config error, got {other:?}"),
        }
    }

    #[test]
    fn invalid_language_is_config_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, "[translate]\ntarget = \"de\"\n").unwrap();
        assert!(matches!(Settings::load(&path), Err(CoreError::Config(_))));
    }

    #[test]
    fn invalid_file_is_config_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, "[history]\nenabled = \"maybe\"\n").unwrap();
        assert!(matches!(Settings::load(&path), Err(CoreError::Config(_))));
    }
}
