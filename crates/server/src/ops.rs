//! Lookup, suggest and info as the HTTP API and the MCP tools both answer them
//! (contracts/http-api.md, mcp-tools.md): one place for their checks and results, so the
//! two cannot drift (FR-023).

use offlinegloss_core::api::{
    API_VERSION, ApiError, ErrorCode, LookupParams, ServerInfo, SuggestParams, SuggestResult,
    core_api_error,
};
use offlinegloss_core::dict::{LookupQuery, LookupResult, lookup, registry};
use offlinegloss_core::paths::Paths;
use offlinegloss_core::userdata::db::UserDb;

use crate::worker::Worker;

/// Longest `q` of lookup and suggest, in characters.
pub const MAX_QUERY_CHARS: usize = 200;
/// Default and largest `limit` of lookup and suggest.
pub const DEFAULT_LIMIT: u32 = 10;
pub const MAX_LIMIT: u32 = 50;

fn invalid(message: impl Into<String>) -> ApiError {
    ApiError::new(ErrorCode::InvalidInput, message)
}

/// Checks `q` and `limit` of lookup and suggest.
pub fn check_dict_params(p: &LookupParams) -> Result<(), ApiError> {
    if p.q.trim().is_empty() {
        return Err(invalid("q must not be empty"));
    }
    if p.q.chars().count() > MAX_QUERY_CHARS {
        return Err(invalid(format!(
            "q is too long: the limit is {MAX_QUERY_CHARS} characters"
        )));
    }
    if let Some(l) = p.limit
        && !(1..=MAX_LIMIT).contains(&l)
    {
        return Err(invalid(format!("limit must be 1–{MAX_LIMIT}")));
    }
    Ok(())
}

/// Runs a dictionary query on a blocking thread with its own database connection; never
/// waits for the generation worker (SC-004).
async fn with_dicts<T: Send + 'static>(
    paths: Paths,
    f: impl FnOnce(&[registry::OpenDict]) -> offlinegloss_core::Result<T> + Send + 'static,
) -> Result<T, ApiError> {
    let r = tokio::task::spawn_blocking(move || {
        let db = UserDb::open(&paths.user_db())?;
        let dicts = registry::open_enabled(&db, &paths, &[])?;
        drop(db);
        f(&dicts)
    })
    .await
    .map_err(|_| ApiError::new(ErrorCode::Internal, "the dictionary query failed"))?;
    r.map_err(|e| core_api_error(&e))
}

/// `GET /v1/dict/lookup`, the `lookup` tool.
pub async fn lookup(paths: Paths, p: LookupParams) -> Result<LookupResult, ApiError> {
    check_dict_params(&p)?;
    let query = LookupQuery {
        text: p.q,
        lang: p.lang,
        limit: p.limit.unwrap_or(DEFAULT_LIMIT) as usize,
        dicts: Vec::new(),
    };
    with_dicts(paths, move |d| lookup::lookup(d, &query)).await
}

/// `GET /v1/dict/suggest`, the `suggest` tool.
pub async fn suggest(paths: Paths, p: SuggestParams) -> Result<SuggestResult, ApiError> {
    check_dict_params(&p)?;
    let limit = p.limit.unwrap_or(DEFAULT_LIMIT) as usize;
    let (prefix, lang) = (p.q, p.lang);
    let q = prefix.clone();
    let suggestions = with_dicts(paths, move |d| lookup::suggest(d, &q, lang, limit)).await?;
    Ok(SuggestResult {
        prefix,
        suggestions,
    })
}

/// `GET /v1/info`, the `info` tool.
pub async fn info(worker: &Worker) -> Result<ServerInfo, ApiError> {
    let backend = worker.info().await?;
    Ok(ServerInfo {
        server_version: env!("CARGO_PKG_VERSION").into(),
        api_version: API_VERSION,
        backend,
    })
}
