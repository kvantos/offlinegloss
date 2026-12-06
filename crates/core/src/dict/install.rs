//! Catalog install/update on local files (data-model.md §5): verify the
//! downloaded `.part` → decompress → activate. The download itself lives in
//! `offlinegloss-remote`; nothing here touches the network.

use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::Path;

use sha2::{Digest, Sha256};

use super::activate::activate;
use super::catalog::CatalogItem;
use super::ogdict::DictMeta;
use crate::cancel::CancelFlag;
use crate::paths::Paths;
use crate::userdata::db::UserDb;
use crate::{CoreError, Result};

const CHUNK: usize = 1 << 20;

/// Lowercase hex SHA-256 of a file, checking `cancel` between chunks.
pub fn sha256_file(path: &Path, cancel: &CancelFlag) -> Result<String> {
    let mut file = BufReader::new(File::open(path).map_err(|e| CoreError::io(path, e))?);
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; CHUNK];
    loop {
        cancel.check()?;
        let n = file.read(&mut buf).map_err(|e| CoreError::io(path, e))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

/// Installs `item` from a fully downloaded `part` file:
///
/// 1. SHA-256 must equal `item.sha256`; otherwise the `.part` is deleted and
///    [`CoreError::Integrity`] is returned (a fresh download is needed).
/// 2. Decompress to `.partial/<id>.ogdict.tmp`.
/// 3. [`activate`] with Meta.id = CatalogItem.id, replacing an older version
///    while keeping its enabled flag and position.
///
/// On success the `.part` is removed. On cancellation the `.part` is kept
/// (it is complete and verified on the next attempt); temporary files are
/// always removed.
pub fn install_from_part(
    db: &UserDb,
    paths: &Paths,
    item: &CatalogItem,
    part: &Path,
    cancel: &CancelFlag,
) -> Result<DictMeta> {
    let actual = sha256_file(part, cancel)?;
    if actual != item.sha256 {
        let _ = fs::remove_file(part);
        return Err(CoreError::Integrity(format!(
            "'{}' download has checksum {actual}, expected {}; the corrupt file was deleted, \
             please retry",
            item.id, item.sha256
        )));
    }

    let tmp = paths.partial_dir().join(format!("{}.ogdict.tmp", item.id));
    if let Err(e) = decompress(part, &tmp, cancel) {
        let _ = fs::remove_file(&tmp);
        if !matches!(e, CoreError::Cancelled) {
            // The checksum matched, so the published file itself is bad;
            // retrying the same bytes would not help.
            let _ = fs::remove_file(part);
        }
        return Err(e);
    }
    let meta = activate(db, paths, &tmp, Some(&item.id), true, cancel)?;
    let _ = fs::remove_file(part);
    Ok(meta)
}

fn decompress(src: &Path, dst: &Path, cancel: &CancelFlag) -> Result<()> {
    let input = BufReader::new(File::open(src).map_err(|e| CoreError::io(src, e))?);
    let mut decoder = ruzstd::decoding::StreamingDecoder::new(input)
        .map_err(|e| CoreError::invalid(src, format!("not a zstd file: {e}")))?;
    let mut out = BufWriter::new(File::create(dst).map_err(|e| map_create_err(dst, e))?);
    let mut buf = vec![0u8; CHUNK];
    loop {
        cancel.check()?;
        let n = decoder
            .read(&mut buf)
            .map_err(|e| CoreError::invalid(src, format!("corrupt zstd data: {e}")))?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n])
            .map_err(|e| CoreError::io(dst, e))?;
    }
    let file = out
        .into_inner()
        .map_err(|e| CoreError::io(dst, e.into_error()))?;
    file.sync_all().map_err(|e| CoreError::io(dst, e))
}

pub(crate) fn map_create_err(path: &Path, e: std::io::Error) -> CoreError {
    if e.kind() == std::io::ErrorKind::PermissionDenied {
        CoreError::NotWritable {
            path: path.parent().unwrap_or(path).to_path_buf(),
        }
    } else {
        CoreError::io(path, e)
    }
}
