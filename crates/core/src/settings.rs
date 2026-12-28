//! User settings stored in an optional `config.toml` (data-model.md §3).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::lang::Lang;
use crate::write::WriteSettings;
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
    /// `[server]` (specs/003-home-server data-model.md §1).
    #[serde(skip_serializing_if = "is_default")]
    pub server: ServerSettings,
    /// `[remote]`: the server this machine's CLI and `mcp` use (data-model.md §1).
    #[serde(skip_serializing_if = "is_default")]
    pub remote: RemoteSettings,
    /// `[write]` (specs/008-writing-assistant data-model.md §4).
    #[serde(skip_serializing_if = "is_default")]
    pub write: WriteSettings,
}

fn is_default<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

/// Default listen address of `serve` (specs/003-home-server research R7).
pub const DEFAULT_LISTEN: &str = "127.0.0.1:7737";
/// Default Ollama address (research R9).
pub const DEFAULT_OLLAMA_URL: &str = "http://127.0.0.1:11434";
/// Upper limit of `server.queue_wait_secs`.
pub const MAX_QUEUE_WAIT_SECS: u64 = 300;

/// The generation engine of `serve`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ServerEngine {
    /// The machine's own models (llama.cpp).
    #[default]
    Local,
    Ollama,
}

impl ServerEngine {
    pub fn as_str(self) -> &'static str {
        match self {
            ServerEngine::Local => "local",
            ServerEngine::Ollama => "ollama",
        }
    }
}

impl std::str::FromStr for ServerEngine {
    type Err = String;
    fn from_str(s: &str) -> std::result::Result<Self, String> {
        match s {
            "local" => Ok(ServerEngine::Local),
            "ollama" => Ok(ServerEngine::Ollama),
            _ => Err(format!("unknown engine '{s}' (expected local or ollama)")),
        }
    }
}

/// `[server]` (data-model.md §1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ServerSettings {
    /// `addr:port` to listen on (research R7).
    pub listen: Vec<String>,
    pub engine: ServerEngine,
    pub ollama_url: String,
    /// Required with `engine = "ollama"` (checked by `serve`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ollama_model: Option<String>,
    /// Ollama model for translations; default `ollama_model`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ollama_translate_model: Option<String>,
    /// How long a generation request waits for the model before `busy` (research R3).
    pub queue_wait_secs: u64,
}

impl Default for ServerSettings {
    fn default() -> Self {
        Self {
            listen: vec![DEFAULT_LISTEN.to_owned()],
            engine: ServerEngine::Local,
            ollama_url: DEFAULT_OLLAMA_URL.to_owned(),
            ollama_model: None,
            ollama_translate_model: None,
            queue_wait_secs: 10,
        }
    }
}

impl ServerSettings {
    /// The listen addresses as socket addresses; an invalid one is a configuration error.
    pub fn listen_addrs(&self) -> Result<Vec<std::net::SocketAddr>> {
        parse_listen(&self.listen)
    }

    /// Checks every `[server]` value (data-model.md §1 validation).
    pub fn validate(&self) -> Result<()> {
        self.listen_addrs()?;
        check_queue_wait(self.queue_wait_secs)?;
        check_http_url("server.ollama_url", &self.ollama_url)?;
        Ok(())
    }
}

/// Parses `addr:port` values (`127.0.0.1:7737`, `[::1]:7737`, `0.0.0.0:7737`).
pub fn parse_listen(listen: &[String]) -> Result<Vec<std::net::SocketAddr>> {
    if listen.is_empty() {
        return Err(CoreError::Config(
            "server.listen: at least one address is needed".into(),
        ));
    }
    listen
        .iter()
        .map(|a| {
            a.parse().map_err(|_| {
                CoreError::Config(format!(
                    "server.listen: '{a}' is not an address with a port (e.g. {DEFAULT_LISTEN})"
                ))
            })
        })
        .collect()
}

/// `server.queue_wait_secs` is 0–300.
pub fn check_queue_wait(secs: u64) -> Result<()> {
    if secs > MAX_QUEUE_WAIT_SECS {
        return Err(CoreError::Config(format!(
            "server.queue_wait_secs: at most {MAX_QUEUE_WAIT_SECS} seconds"
        )));
    }
    Ok(())
}

/// An `http://` or `https://` URL with a host.
pub fn check_http_url(key: &str, url: &str) -> Result<()> {
    let rest = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"));
    match rest {
        Some(r) if !r.is_empty() && !r.starts_with('/') => Ok(()),
        _ => Err(CoreError::Config(format!(
            "{key}: expected an http:// or https:// address such as http://192.168.1.20:7737"
        ))),
    }
}

/// `[remote]` (data-model.md §1).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RemoteSettings {
    /// `http(s)://host:port` of an OfflineGloss server; `None` = no server.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// The server's access token. `config.toml` is saved readable only by the user once
    /// this is set (Unix).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
}

impl RemoteSettings {
    pub fn validate(&self) -> Result<()> {
        match &self.url {
            Some(u) => check_http_url("remote.url", u),
            None => Ok(()),
        }
    }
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
        // A token is a secret: owner-only once one is stored (data-model.md §1).
        #[cfg(unix)]
        if self.remote.token.is_some() {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600))
                .map_err(|e| CoreError::io(&tmp, e))?;
        }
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

    // ---- 003 T006: [server] and [remote] (data-model.md §1)

    #[test]
    fn server_and_remote_defaults() {
        let s = Settings::default();
        assert_eq!(s.server.listen, ["127.0.0.1:7737"]);
        assert_eq!(s.server.engine, ServerEngine::Local);
        assert_eq!(s.server.ollama_url, "http://127.0.0.1:11434");
        assert_eq!(s.server.ollama_model, None);
        assert_eq!(s.server.ollama_translate_model, None);
        assert_eq!(s.server.queue_wait_secs, 10);
        assert_eq!(s.remote, RemoteSettings::default());
        s.server.validate().unwrap();
        s.remote.validate().unwrap();
    }

    #[test]
    fn default_sections_are_not_written() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        Settings::default().save(&path).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(
            !text.contains("[server]") && !text.contains("[remote]"),
            "{text}"
        );
    }

    #[test]
    fn server_and_remote_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let mut s = Settings::default();
        s.server.listen = vec!["0.0.0.0:7737".into(), "[::1]:7738".into()];
        s.server.engine = ServerEngine::Ollama;
        s.server.ollama_url = "http://10.0.0.5:11434".into();
        s.server.ollama_model = Some("qwen3:8b".into());
        s.server.ollama_translate_model = Some("gemma3:4b".into());
        s.server.queue_wait_secs = 30;
        s.remote.url = Some("https://desk.example.ts.net".into());
        s.save(&path).unwrap();
        let back = Settings::load(&path).unwrap();
        assert_eq!(back, s);
        assert_eq!(back.server.listen_addrs().unwrap().len(), 2);
    }

    #[test]
    fn server_and_remote_validation() {
        let mut s = ServerSettings {
            listen: vec!["localhost".into()],
            ..ServerSettings::default()
        };
        assert!(matches!(s.validate(), Err(CoreError::Config(m)) if m.contains("localhost")));
        s.listen = vec![];
        assert!(s.validate().is_err());
        s.listen = vec!["127.0.0.1:7737".into()];
        s.queue_wait_secs = 301;
        assert!(s.validate().is_err());
        s.queue_wait_secs = 300;
        s.validate().unwrap();
        s.ollama_url = "127.0.0.1:11434".into();
        assert!(s.validate().is_err());

        for ok in ["http://192.168.1.20:7737", "https://desk.example.ts.net"] {
            let r = RemoteSettings {
                url: Some(ok.into()),
                token: None,
            };
            r.validate().unwrap();
        }
        for bad in ["ftp://x", "192.168.1.20:7737", "http://", "https:///x"] {
            let r = RemoteSettings {
                url: Some(bad.into()),
                token: None,
            };
            assert!(r.validate().is_err(), "{bad}");
        }
        assert_eq!("ollama".parse::<ServerEngine>(), Ok(ServerEngine::Ollama));
        assert!("llama".parse::<ServerEngine>().is_err());
    }

    #[cfg(unix)]
    #[test]
    fn config_with_a_token_is_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let mut s = Settings::default();
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        s.remote.token = Some("secret".into());
        s.save(&path).unwrap();
        assert_eq!(mode(&path), 0o600);
    }

    // ---- 008 T004: [write] (data-model.md §4)

    #[test]
    fn write_defaults() {
        use crate::write::{Audience, Limits, Profile};
        let w = Settings::default().write;
        assert_eq!(w.audience, Audience::General);
        assert!(w.off.is_empty());
        let e = w.limits(Profile::Email);
        assert_eq!(e, Limits::EMAIL);
        assert_eq!(
            (e.sentence_words, e.hard_words, e.paragraph_sentences),
            (20, 30, 5)
        );
        assert_eq!((e.body_sentences, e.grade), (5, 8));
        let d = w.limits(Profile::Document);
        assert_eq!(
            (d.sentence_words, d.hard_words, d.paragraph_sentences),
            (25, 35, 0)
        );
        assert_eq!((d.body_sentences, d.grade), (0, 10));
        // 011 FR-018: sentences count in emails, words elsewhere.
        assert_eq!((e.paragraph_words, d.paragraph_words), (0, 200));
        w.validate().unwrap();
    }

    #[test]
    fn write_round_trip_keeps_other_limits() {
        use crate::write::{Category, Profile};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(
            &path,
            "[write]\noff = [\"filler\"]\n[write.email]\nsentence_words = 25\n",
        )
        .unwrap();
        let mut s = Settings::load(&path).unwrap();
        assert_eq!(s.write.off, [Category::Filler]);
        let e = s.write.limits(Profile::Email);
        assert_eq!((e.sentence_words, e.hard_words), (25, 30));
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path).unwrap(), s);
        // Reset: the starting value applies again.
        s.write.email.sentence_words = None;
        assert_eq!(s.write.limits(Profile::Email).sentence_words, 20);
    }

    #[test]
    fn write_bad_values_are_config_errors() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        for bad in [
            "off = [\"adverbs\"]",
            "profile = \"letter\"",
            "audience = \"boss\"",
        ] {
            fs::write(&path, format!("[write]\n{bad}\n")).unwrap();
            assert!(
                matches!(Settings::load(&path), Err(CoreError::Config(_))),
                "{bad}"
            );
        }
        type Set = fn(&mut crate::write::profile::LimitSettings, u32);
        let keys: [(Set, u32, u32); 5] = [
            (|l, v| l.sentence_words = Some(v), 5, 100),
            (|l, v| l.hard_words = Some(v), 5, 200),
            (|l, v| l.paragraph_sentences = Some(v), 0, 50),
            (|l, v| l.body_sentences = Some(v), 0, 200),
            (|l, v| l.grade = Some(v), 1, 20),
        ];
        for (set, min, max) in keys {
            for (v, ok) in [(min, true), (max, true), (max + 1, false)] {
                let mut w = WriteSettings::default();
                set(&mut w.email, v);
                assert_eq!(w.validate().is_ok(), ok, "{v}");
                let mut w = WriteSettings::default();
                set(&mut w.document, v);
                assert_eq!(w.validate().is_ok(), ok, "{v}");
            }
            if min > 0 {
                let mut w = WriteSettings::default();
                set(&mut w.document, min - 1);
                assert!(w.validate().is_err());
            }
        }
        for (v, ok) in [
            (0, true),
            (1, false),
            (19, false),
            (20, true),
            (2000, true),
            (2001, false),
        ] {
            let mut w = WriteSettings::default();
            w.document.paragraph_words = Some(v);
            assert_eq!(w.validate().is_ok(), ok, "{v}");
        }
    }
}
