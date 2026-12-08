//! Catalog fetching with offline cache fallback.

use std::time::Duration;

use offlinegloss_core::CoreError;
use offlinegloss_core::dict::catalog::{self, Catalog};
use offlinegloss_core::llm::catalog::{self as model_catalog, ModelCatalog};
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

/// The model catalog to use (specs/002-local-llm research R6) and where it came from.
#[derive(Debug, Clone)]
pub struct FetchedModelCatalog {
    pub catalog: ModelCatalog,
    /// `fetched`: downloaded now and newer than the built-in copy; `cached`: an earlier
    /// download newer than the built-in copy; `builtin`: the copy in this build.
    pub source: &'static str,
    /// The network was needed but unavailable (an offline note is shown).
    pub offline: bool,
}

/// Fetches the published model catalog at `url`, caches it, and returns whichever is
/// newer: the fetched or the built-in catalog. Offline: the cached or built-in catalog
/// with `offline: true` (never an error, contracts/cli.md `model catalog`). A fetched
/// catalog that fails validation is an error.
pub async fn fetch_model_catalog(
    client: &reqwest::Client,
    url: &str,
    paths: &Paths,
) -> Result<FetchedModelCatalog, RemoteError> {
    match fetch_live(client, url).await {
        Ok(text) => {
            let fetched = ModelCatalog::parse(&text)?;
            model_catalog::save_cache(paths, url, &fetched)?;
            let builtin = ModelCatalog::builtin();
            Ok(if fetched.is_newer_than(&builtin) {
                FetchedModelCatalog {
                    catalog: fetched,
                    source: "fetched",
                    offline: false,
                }
            } else {
                FetchedModelCatalog {
                    catalog: builtin,
                    source: "builtin",
                    offline: false,
                }
            })
        }
        Err(RemoteError::Network(_) | RemoteError::Http { .. }) => {
            let mut c = local_model_catalog(paths);
            c.offline = true;
            Ok(c)
        }
        Err(e) => Err(e),
    }
}

/// The model catalog without network access: cached if newer, else built-in.
pub fn local_model_catalog(paths: &Paths) -> FetchedModelCatalog {
    let builtin = ModelCatalog::builtin();
    match model_catalog::load_cache(paths) {
        Some(c) if c.catalog.is_newer_than(&builtin) => FetchedModelCatalog {
            catalog: c.catalog,
            source: "cached",
            offline: false,
        },
        _ => FetchedModelCatalog {
            catalog: builtin,
            source: "builtin",
            offline: false,
        },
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
