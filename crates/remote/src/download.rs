//! Resumable, cancellable HTTP downloads (research.md R6).

use std::path::Path;

use offlinegloss_core::cancel::CancelFlag;
use reqwest::StatusCode;
use reqwest::header::{CONTENT_RANGE, RANGE};
use tokio::fs::OpenOptions;
use tokio::io::AsyncWriteExt;

use crate::RemoteError;

/// Progress report passed to the callback after every chunk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    /// Bytes present in the `.part` file so far.
    pub downloaded: u64,
    /// Total size, if the server told us.
    pub total: Option<u64>,
    /// Whether this download continued an earlier one.
    pub resumed: bool,
}

const FLUSH_EVERY: u64 = 8 << 20;

/// Downloads `url` into `part`, continuing an existing partial file with an
/// HTTP `Range` request when the server supports it.
///
/// - `206 Partial Content` (matching offset): appends.
/// - `200 OK`: the server ignored the range; the file is restarted.
/// - `416 Range Not Satisfiable`: the file is already complete.
///
/// On cancellation the data received so far is flushed and kept, so the next
/// call resumes. Integrity is checked by the caller (SHA-256 from the catalog).
pub async fn download(
    client: &reqwest::Client,
    url: &str,
    part: &Path,
    mut on_progress: impl FnMut(Progress),
    cancel: &CancelFlag,
) -> Result<Progress, RemoteError> {
    let io = |e: std::io::Error| {
        // ENOSPC: keep the `.part` and say how to continue (spec edge case "Disk full").
        if e.kind() == std::io::ErrorKind::StorageFull || e.raw_os_error() == Some(28) {
            RemoteError::DiskFull {
                path: part.to_path_buf(),
            }
        } else {
            RemoteError::Io {
                path: part.to_path_buf(),
                source: e,
            }
        }
    };
    let existing = match tokio::fs::metadata(part).await {
        Ok(m) => m.len(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => 0,
        Err(e) => return Err(io(e)),
    };

    let mut req = client.get(url);
    if existing > 0 {
        req = req.header(RANGE, format!("bytes={existing}-"));
    }
    let mut resp = req.send().await?;

    let (append, start) = match resp.status() {
        StatusCode::PARTIAL_CONTENT if range_start(&resp) == Some(existing) => (true, existing),
        StatusCode::RANGE_NOT_SATISFIABLE if existing > 0 => {
            let done = Progress {
                downloaded: existing,
                total: Some(existing),
                resumed: true,
            };
            on_progress(done);
            return Ok(done);
        }
        s if s.is_success() && s != StatusCode::PARTIAL_CONTENT => (false, 0),
        StatusCode::PARTIAL_CONTENT => {
            // Unexpected range: start over without a Range header.
            drop(resp);
            tokio::fs::remove_file(part).await.map_err(io)?;
            return Box::pin(download(client, url, part, on_progress, cancel)).await;
        }
        s => {
            return Err(RemoteError::Http {
                status: s.as_u16(),
                url: url.to_owned(),
            });
        }
    };

    let total = resp.content_length().map(|len| len + start);
    let mut file = OpenOptions::new()
        .create(true)
        .write(true)
        .append(append)
        .truncate(!append)
        .open(part)
        .await
        .map_err(io)?;

    let mut progress = Progress {
        downloaded: start,
        total,
        resumed: append,
    };
    on_progress(progress);
    let mut since_flush = 0u64;
    loop {
        if cancel.is_cancelled() {
            file.flush().await.map_err(io)?;
            return Err(RemoteError::Cancelled);
        }
        let Some(chunk) = resp.chunk().await? else {
            break;
        };
        file.write_all(&chunk).await.map_err(io)?;
        progress.downloaded += chunk.len() as u64;
        since_flush += chunk.len() as u64;
        if since_flush >= FLUSH_EVERY {
            file.flush().await.map_err(io)?;
            since_flush = 0;
        }
        on_progress(progress);
    }
    file.flush().await.map_err(io)?;
    file.sync_all().await.map_err(io)?;
    Ok(progress)
}

/// Start offset from `Content-Range: bytes <start>-<end>/<total>`.
fn range_start(resp: &reqwest::Response) -> Option<u64> {
    let v = resp.headers().get(CONTENT_RANGE)?.to_str().ok()?;
    v.strip_prefix("bytes ")?
        .split('-')
        .next()?
        .trim()
        .parse()
        .ok()
}
