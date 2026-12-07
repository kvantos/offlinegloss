//! Downloads pinned sources into the local cache and checks their sha256.

use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use offlinegloss_core::cancel::CancelFlag;
use offlinegloss_core::dict::install::sha256_file;

use crate::sources::Source;

pub fn sha256(path: &Path) -> anyhow::Result<String> {
    Ok(sha256_file(path, &CancelFlag::new())?)
}

/// Downloads `url` to `dest` (resuming a partial `.part`), returning the path.
pub fn download_to(url: &str, dest: &Path) -> anyhow::Result<()> {
    let part = dest.with_extension("part");
    let rt = tokio::runtime::Runtime::new()?;
    rt.block_on(async {
        let client = offlinegloss_remote::client()?;
        let mut last = 0u64;
        offlinegloss_remote::download::download(
            &client,
            url,
            &part,
            |p| {
                if p.downloaded >= last + (64 << 20) {
                    last = p.downloaded;
                    eprintln!("  {} MB", p.downloaded >> 20);
                }
            },
            &CancelFlag::new(),
        )
        .await
    })
    .with_context(|| format!("downloading {url}"))?;
    std::fs::rename(&part, dest)?;
    Ok(())
}

/// Returns the cached file for a pinned source, downloading it (from `url`,
/// then `mirror_url`) if missing. Fails unless its sha256 matches the pin.
pub fn ensure_source(key: &str, src: &Source, cache: &Path) -> anyhow::Result<PathBuf> {
    if !src.is_pinned() {
        bail!("source '{key}' is not pinned; run `dictbuild pin {key}` first");
    }
    std::fs::create_dir_all(cache)?;
    let path = cache.join(src.cache_name(key));
    if path.exists() && sha256(&path)? == src.sha256 {
        return Ok(path);
    }
    let urls = std::iter::once(src.url.as_str()).chain(src.mirror_url.as_deref());
    for url in urls {
        let _ = std::fs::remove_file(&path);
        eprintln!("Downloading {key} from {url}");
        if let Err(e) = download_to(url, &path) {
            eprintln!("  failed: {e:#}");
            continue;
        }
        let actual = sha256(&path)?;
        if actual == src.sha256 {
            return Ok(path);
        }
        eprintln!("  sha256 {actual} does not match the pin (upstream changed)");
    }
    let _ = std::fs::remove_file(&path);
    bail!(
        "no copy of source '{key}' matches sha256 {}; re-pin with `dictbuild pin {key}` \
         or provide mirror_url",
        src.sha256
    )
}

/// `dictbuild pin`: fetches the current upstream file and records its sha256
/// and today's date.
pub fn pin(key: &str, src: &mut Source, cache: &Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(cache)?;
    let path = cache.join(src.cache_name(key));
    let _ = std::fs::remove_file(&path);
    eprintln!("Downloading {key} from {}", src.url);
    download_to(&src.url, &path)?;
    src.sha256 = sha256(&path)?;
    src.date = time::OffsetDateTime::now_utc().date().to_string();
    eprintln!("Pinned {key}: {} ({})", src.sha256, src.date);
    Ok(())
}
