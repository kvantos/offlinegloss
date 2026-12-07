//! Catalog fetching with offline cache fallback.

use std::time::Duration;

use offlinegloss_core::CoreError;
use offlinegloss_core::dict::catalog::{self, Catalog};
use offlinegloss_core::paths::Paths;

use crate::RemoteError;

/// A catalog plus where it came from.
#[derive(Debug, Clone)]
pub struct FetchedCatalog {
    pub catalog: Catalog,
    pub fetched_at: String,
    /// `true` when the network was unavailable and the cached copy is used.
    pub offline: bool,
}

/// Downloads and validates the catalog at `url`, updating the local cache.
/// If the server cannot be reached, falls back to the cached catalog
/// (`offline: true`); without a cache the network error is returned.
/// A catalog that the server returns but that fails validation is an error
/// (not silently replaced by the cache).
pub async fn fetch_catalog(
    client: &reqwest::Client,
    url: &str,
    paths: &Paths,
) -> Result<FetchedCatalog, RemoteError> {
    match fetch_live(client, url).await {
        Ok(text) => {
            let catalog = Catalog::parse(&text)?;
            let cached = catalog::save_cache(paths, url, &catalog)?;
            Ok(FetchedCatalog {
                catalog,
                fetched_at: cached.fetched_at,
                offline: false,
            })
        }
        Err(e @ (RemoteError::Network(_) | RemoteError::Http { .. })) => cached(paths).ok_or(e),
        Err(e) => Err(e),
    }
}

/// The cached catalog, if any, marked offline.
pub fn cached(paths: &Paths) -> Option<FetchedCatalog> {
    catalog::load_cache(paths).map(|c| FetchedCatalog {
        catalog: c.catalog,
        fetched_at: c.fetched_at,
        offline: true,
    })
}

async fn fetch_live(client: &reqwest::Client, url: &str) -> Result<String, RemoteError> {
    if !catalog::is_allowed_url(url) {
        return Err(RemoteError::Core(CoreError::Config(format!(
            "catalog_url {url} must use https:// (plain http only for localhost)"
        ))));
    }
    let resp = client
        .get(url)
        .timeout(Duration::from_secs(30))
        .send()
        .await?;
    if !resp.status().is_success() {
        return Err(RemoteError::Http {
            status: resp.status().as_u16(),
            url: url.to_owned(),
        });
    }
    Ok(resp.text().await?)
}
