//! Data and config locations (research.md R8).
//!
//! Data directory precedence: explicit override (CLI `--data-dir`) >
//! `OFFLINEGLOSS_DATA_DIR` > `data_dir` in config.toml > platform default.
//! Config file: `OFFLINEGLOSS_CONFIG` > platform config dir.

use std::fs;
use std::path::{Path, PathBuf};

use crate::{CoreError, Result};

pub const ENV_DATA_DIR: &str = "OFFLINEGLOSS_DATA_DIR";
pub const ENV_CONFIG: &str = "OFFLINEGLOSS_CONFIG";

#[derive(Debug, Clone)]
pub struct Paths {
    data_dir: PathBuf,
}

fn project_dirs() -> Result<directories::ProjectDirs> {
    directories::ProjectDirs::from("", "", "offlinegloss")
        .ok_or_else(|| CoreError::Config("cannot determine home directory".into()))
}

/// Location of `config.toml`.
pub fn config_file() -> Result<PathBuf> {
    if let Some(p) = std::env::var_os(ENV_CONFIG) {
        return Ok(PathBuf::from(p));
    }
    Ok(project_dirs()?.config_dir().join("config.toml"))
}

impl Paths {
    /// Resolves the data directory without touching the file system.
    pub fn resolve(cli_override: Option<&Path>, config_data_dir: Option<&Path>) -> Result<Self> {
        let data_dir = if let Some(p) = cli_override {
            p.to_path_buf()
        } else if let Some(p) = std::env::var_os(ENV_DATA_DIR).filter(|v| !v.is_empty()) {
            PathBuf::from(p)
        } else if let Some(p) = config_data_dir {
            p.to_path_buf()
        } else {
            project_dirs()?.data_dir().to_path_buf()
        };
        Ok(Self { data_dir })
    }

    /// Uses `dir` as the data directory (tests, embedding).
    pub fn at(dir: impl Into<PathBuf>) -> Self {
        Self {
            data_dir: dir.into(),
        }
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }
    pub fn dictionaries_dir(&self) -> PathBuf {
        self.data_dir.join("dictionaries")
    }
    pub fn partial_dir(&self) -> PathBuf {
        self.dictionaries_dir().join(".partial")
    }
    pub fn user_db(&self) -> PathBuf {
        self.data_dir.join("user.db")
    }
    pub fn catalog_cache(&self) -> PathBuf {
        self.data_dir.join("catalog.cache.json")
    }
    /// Installed catalog models (`<id>.gguf`, specs/002-local-llm data-model.md).
    pub fn models_dir(&self) -> PathBuf {
        self.data_dir.join("models")
    }
    /// In-progress model downloads (`*.part`).
    pub fn models_partial_dir(&self) -> PathBuf {
        self.models_dir().join(".partial")
    }
    /// Last fetched model catalog.
    pub fn model_catalog_cache(&self) -> PathBuf {
        self.data_dir.join("models.cache.json")
    }
    /// Evaluation reports.
    pub fn eval_dir(&self) -> PathBuf {
        self.data_dir.join("eval")
    }

    /// Creates the directory layout, checks it is writable and removes stale
    /// temporary files left by interrupted imports/installs (`.partial/*.tmp`).
    /// Resumable downloads (`*.part`) are kept.
    pub fn ensure(&self) -> Result<()> {
        for dir in [
            self.data_dir.clone(),
            self.dictionaries_dir(),
            self.partial_dir(),
            self.models_dir(),
            self.models_partial_dir(),
        ] {
            fs::create_dir_all(&dir).map_err(|e| not_writable_or_io(&dir, e))?;
        }
        let probe = self.data_dir.join(".write-test");
        fs::write(&probe, b"").map_err(|e| not_writable_or_io(&self.data_dir, e))?;
        let _ = fs::remove_file(&probe);

        let partial = self.partial_dir();
        let entries = fs::read_dir(&partial).map_err(|e| CoreError::io(&partial, e))?;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|ext| ext == "tmp") {
                let _ = fs::remove_file(&path);
            }
        }
        Ok(())
    }
}

fn not_writable_or_io(path: &Path, e: std::io::Error) -> CoreError {
    match e.kind() {
        std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::ReadOnlyFilesystem => {
            CoreError::NotWritable {
                path: path.to_path_buf(),
            }
        }
        _ => CoreError::io(path, e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn override_wins() {
        let p = Paths::resolve(Some(Path::new("/x")), Some(Path::new("/y"))).unwrap();
        assert_eq!(p.data_dir(), Path::new("/x"));
        assert_eq!(p.user_db(), Path::new("/x/user.db"));
        assert_eq!(p.partial_dir(), Path::new("/x/dictionaries/.partial"));
    }

    #[test]
    fn ensure_creates_layout_and_cleans_tmp() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::at(dir.path().join("data"));
        paths.ensure().unwrap();
        let tmp = paths.partial_dir().join("x.ogdict.tmp");
        let part = paths.partial_dir().join("x-1.ogdict.zst.part");
        fs::write(&tmp, b"t").unwrap();
        fs::write(&part, b"p").unwrap();
        paths.ensure().unwrap();
        assert!(!tmp.exists());
        assert!(part.exists());
    }

    #[cfg(unix)]
    #[test]
    fn unwritable_dir_is_reported() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let ro = dir.path().join("ro");
        fs::create_dir(&ro).unwrap();
        fs::set_permissions(&ro, fs::Permissions::from_mode(0o555)).unwrap();
        // Root ignores permissions; skip in that case.
        if fs::write(ro.join("probe"), b"").is_ok() {
            return;
        }
        let err = Paths::at(ro.join("data")).ensure().unwrap_err();
        assert!(matches!(err, CoreError::NotWritable { .. }), "{err:?}");
        assert!(err.to_string().contains("ro"));
    }
}
