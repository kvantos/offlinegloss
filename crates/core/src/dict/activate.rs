//! Shared final step of catalog install and StarDict import (data-model.md §5):
//! validate a finished temporary `.ogdict`, move it into place atomically and
//! register it.

use std::fs;
use std::path::Path;

use super::ogdict::{self, DictMeta};
use super::registry;
use crate::cancel::CancelFlag;
use crate::paths::Paths;
use crate::userdata::db::UserDb;
use crate::{CoreError, Result};

/// Activates `tmp` (normally `dictionaries/.partial/<id>.ogdict.tmp`).
///
/// - `expected_id`: Meta.id must equal it (catalog installs).
/// - `replace`: if Dictionaries.id already exists, replace its file, keeping
///   Dictionaries.enabled and Dictionaries.position; otherwise fail with `Conflict`.
///
/// On every error or cancellation the temporary file is deleted and the
/// registry is left unchanged.
pub fn activate(
    db: &UserDb,
    paths: &Paths,
    tmp: &Path,
    expected_id: Option<&str>,
    replace: bool,
    cancel: &CancelFlag,
) -> Result<DictMeta> {
    let result = activate_inner(db, paths, tmp, expected_id, replace, cancel);
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

fn activate_inner(
    db: &UserDb,
    paths: &Paths,
    tmp: &Path,
    expected_id: Option<&str>,
    replace: bool,
    cancel: &CancelFlag,
) -> Result<DictMeta> {
    cancel.check()?;
    let meta = ogdict::validate(tmp)?;
    if let Some(expected) = expected_id {
        if meta.id != expected {
            return Err(CoreError::Integrity(format!(
                "downloaded dictionary has id '{}' but '{expected}' was expected",
                meta.id
            )));
        }
    }
    let existing = registry::exists(db, &meta.id)?;
    if existing && !replace {
        return Err(CoreError::Conflict(format!(
            "dictionary '{}' is already installed",
            meta.id
        )));
    }
    cancel.check()?;

    let file = format!("{}.ogdict", meta.id);
    let target = paths.dictionaries_dir().join(&file);
    fs::rename(tmp, &target).map_err(|e| CoreError::io(&target, e))?;
    if existing {
        registry::update_row(db, &file, &meta)?;
    } else {
        registry::insert_row(db, &file, &meta)?;
    }
    Ok(meta)
}
