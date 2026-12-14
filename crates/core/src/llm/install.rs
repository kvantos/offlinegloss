//! Catalog model install on local files (data-model.md §6 "Model install"): verify the
//! downloaded `.part` → check the GGUF header → atomic rename to `models/<id>.gguf` →
//! registry row → first model becomes active. The download itself lives in
//! `offlinegloss-remote`.

use std::fs;
use std::path::Path;

use super::catalog::CatalogModel;
use super::gguf;
use super::registry::{self, InstalledModel};
use crate::cancel::CancelFlag;
use crate::dict::install::sha256_file;
use crate::paths::Paths;
use crate::userdata::db::UserDb;
use crate::{CoreError, Result};

#[derive(Debug, Clone, PartialEq)]
pub struct InstallOutcome {
    pub model: InstalledModel,
    /// The model became the active one (no usable model was active before).
    pub became_active: bool,
    /// A translation-only model became `translate.model` (none was set before; 007).
    pub became_translation: bool,
}

/// Installs `item` from its complete download `part`.
///
/// A checksum mismatch or an unreadable model deletes the `.part` (a fresh download is
/// needed). On cancellation the `.part` is kept. Updating replaces the old file only once
/// the new one is verified (atomic rename over it).
pub fn install_from_part(
    db: &UserDb,
    paths: &Paths,
    config_file: &Path,
    item: &CatalogModel,
    part: &Path,
    cancel: &CancelFlag,
) -> Result<InstallOutcome> {
    let actual = sha256_file(part, cancel)?;
    if actual != item.sha256 {
        let _ = fs::remove_file(part);
        return Err(CoreError::Integrity(format!(
            "'{}' download has checksum {actual}, expected {}; the corrupt file was deleted, \
             please retry",
            item.id, item.sha256
        )));
    }
    let info = match gguf::read(part).and_then(|i| i.validate(part).map(|()| i)) {
        Ok(i) => i,
        Err(e) => {
            // The checksum matched, so the published file itself is unusable.
            let _ = fs::remove_file(part);
            return Err(e);
        }
    };
    cancel.check()?;

    let dest = paths.models_dir().join(item.file_name());
    fs::rename(part, &dest).map_err(|e| CoreError::io(&dest, e))?;
    let model = registry::catalog_row(item, info.meta, info.file_size);
    registry::upsert(db, &model)?;

    let (became_active, became_translation) = registry::assign_first_role(db, config_file, &model)?;
    Ok(InstallOutcome {
        model,
        became_active,
        became_translation,
    })
}
