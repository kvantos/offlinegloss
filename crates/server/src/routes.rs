//! The HTTP API v1 (specs/003-home-server contracts/http-api.md): handlers, the token and
//! browser-protection middleware, the body limit and error responses (research R5, R6).

use std::sync::Arc;
use std::time::Instant;

use axum::Router;
use axum::body::Bytes;
use axum::extract::rejection::{BytesRejection, QueryRejection};
use axum::extract::{DefaultBodyLimit, Extension, Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use offlinegloss_core::api::{
    API_VERSION, ApiError, ErrorBody, ErrorCode, ExplainApiRequest, Health, LookupParams,
    MAX_BODY_BYTES, ServerInfo, SuggestParams, SuggestResult, TranslateApiRequest, core_api_error,
};
use offlinegloss_core::dict::{LookupQuery, LookupResult, lookup, registry};
use offlinegloss_core::llm::{explain, translate};
use offlinegloss_core::paths::Paths;
use offlinegloss_core::userdata::db::UserDb;
use serde::de::DeserializeOwned;

use crate::log::{LogEntry, LoggedByBody, RequestLog, RequestStart, operation};
use crate::sse;
use crate::token::constant_time_eq;
use crate::worker::{JobOutput, JobRequest, Worker};

/// Longest `q` of lookup and suggest, in characters.
pub const MAX_QUERY_CHARS: usize = 200;
/// Default and largest `limit` of lookup and suggest.
pub const DEFAULT_LIMIT: u32 = 10;
pub const MAX_LIMIT: u32 = 50;

/// How requests prove they may use the server.
#[derive(Clone)]
pub enum Auth {
    /// `Authorization: Bearer <token>` on everything except `GET /v1/health`.
    Token(Arc<str>),
    /// `serve --no-auth` (loopback only): no token, but the `Host` must be local.
    None,
}

/// What the handlers share.
#[derive(Clone)]
pub struct AppState {
    pub worker: Worker,
    pub paths: Paths,
    pub auth: Auth,
    pub log: RequestLog,
}

/// The v1 router.
pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/v1/health", get(health))
        .route("/v1/info", get(info))
        .route("/v1/dict/lookup", get(lookup_handler))
        .route("/v1/dict/suggest", get(suggest_handler))
        .route("/v1/translate", post(translate_handler))
        .route("/v1/explain", post(explain_handler))
        .fallback(not_found)
        .method_not_allowed_fallback(method_not_allowed)
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .layer(middleware::from_fn_with_state(state.clone(), protect))
        .layer(middleware::from_fn_with_state(state.clone(), log_request))
        .with_state(state)
}

// ------------------------------------------------------------------ errors

/// An [`ApiError`] as an HTTP response: status (research R5), `{"error": …}` body,
/// `Retry-After` for `busy`, `WWW-Authenticate` for `unauthorized`.
#[derive(Debug)]
pub struct Failure(pub ApiError);

impl From<ApiError> for Failure {
    fn from(e: ApiError) -> Self {
        Self(e)
    }
}

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        let e = self.0;
        let status =
            StatusCode::from_u16(e.code.http_status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let retry = e.retry_after;
        let code = e.code;
        let mut res = (status, axum::Json(ErrorBody { error: e })).into_response();
        if let Some(secs) = retry {
            res.headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from(secs));
        }
        if code == ErrorCode::Unauthorized {
            res.headers_mut()
                .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
        }
        res
    }
}

fn fail(code: ErrorCode, message: impl Into<String>) -> Failure {
    Failure(ApiError::new(code, message))
}

fn invalid(message: impl Into<String>) -> Failure {
    fail(ErrorCode::InvalidInput, message)
}

async fn not_found() -> Failure {
    fail(
        ErrorCode::NotFound,
        "unknown path; the API is described in docs/api.md",
    )
}

async fn method_not_allowed() -> Response {
    let mut res = invalid("this method is not used on this path (see docs/api.md)").into_response();
    *res.status_mut() = StatusCode::METHOD_NOT_ALLOWED;
    res
}

// ------------------------------------------------------------------ middleware

/// One log line per request (research R14). Event streams log themselves when they end.
async fn log_request(State(st): State<AppState>, mut req: Request, next: Next) -> Response {
    let start = RequestStart {
        op: operation(req.uri().path()),
        started: Instant::now(),
    };
    req.extensions_mut().insert(start);
    let res = next.run(req).await;
    if res.extensions().get::<LoggedByBody>().is_none() {
        let mut entry = LogEntry::new(st.log.clone(), start.op, start.started);
        entry.finish(res.status().as_u16(), None);
    }
    res
}

/// Browser protection and the token (research R6): any `Origin` header → 403; with
/// `--no-auth` a non-local `Host` → 403; otherwise every path but `/v1/health` needs the
/// bearer token → 401. Runs before the body is read, so a request with a wrong token
/// gets 401 whatever its body.
async fn protect(State(st): State<AppState>, req: Request, next: Next) -> Response {
    if req.headers().contains_key(header::ORIGIN) {
        return fail(
            ErrorCode::Forbidden,
            "requests from web pages are not accepted (the request has an Origin header)",
        )
        .into_response();
    }
    match &st.auth {
        Auth::None => {
            if !local_host(req.headers()) {
                return fail(
                    ErrorCode::Forbidden,
                    "without a token the server accepts only requests addressed to 127.0.0.1, \
                     localhost or [::1]",
                )
                .into_response();
            }
        }
        Auth::Token(token) => {
            if req.uri().path() != "/v1/health" && !bearer_matches(req.headers(), token) {
                return fail(
                    ErrorCode::Unauthorized,
                    "missing or wrong access token: send `Authorization: Bearer <token>`; \
                     `offlinegloss server token` on the server shows it",
                )
                .into_response();
            }
        }
    }
    next.run(req).await
}

fn bearer_matches(headers: &HeaderMap, token: &str) -> bool {
    let Some(value) = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
    else {
        return false;
    };
    let Some((scheme, given)) = value.trim().split_once(' ') else {
        return false;
    };
    scheme.eq_ignore_ascii_case("bearer")
        && constant_time_eq(given.trim().as_bytes(), token.as_bytes())
}

/// `Host` is `127.0.0.1`, `localhost` or `[::1]`, with any port.
fn local_host(headers: &HeaderMap) -> bool {
    let Some(host) = headers.get(header::HOST).and_then(|v| v.to_str().ok()) else {
        return false;
    };
    let name = if host.starts_with('[') {
        host.split_once(']')
            .map_or(host, |(h, _)| &host[..h.len() + 1])
    } else {
        host.split(':').next().unwrap_or(host)
    };
    matches!(
        name.to_ascii_lowercase().as_str(),
        "127.0.0.1" | "localhost" | "[::1]"
    )
}

// ------------------------------------------------------------------ handlers

async fn health() -> axum::Json<Health> {
    axum::Json(Health {
        status: "ok".into(),
        server_version: env!("CARGO_PKG_VERSION").into(),
        api_version: API_VERSION,
    })
}

async fn info(State(st): State<AppState>) -> Result<axum::Json<ServerInfo>, Failure> {
    let backend = st.worker.info().await?;
    Ok(axum::Json(ServerInfo {
        server_version: env!("CARGO_PKG_VERSION").into(),
        api_version: API_VERSION,
        backend,
    }))
}

/// Checks `q` and `limit` of lookup and suggest.
fn dict_params(p: Result<Query<LookupParams>, QueryRejection>) -> Result<LookupParams, Failure> {
    let Query(p) = p.map_err(|e| invalid(format!("bad query parameters: {}", e.body_text())))?;
    let n = p.q.trim().chars().count();
    if n == 0 {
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
    Ok(p)
}

/// Runs a dictionary query on a blocking thread with its own database connection; never
/// waits for the generation worker (SC-004).
async fn with_dicts<T: Send + 'static>(
    paths: Paths,
    f: impl FnOnce(&[registry::OpenDict]) -> offlinegloss_core::Result<T> + Send + 'static,
) -> Result<T, Failure> {
    let r = tokio::task::spawn_blocking(move || {
        let db = UserDb::open(&paths.user_db())?;
        let dicts = registry::open_enabled(&db, &paths, &[])?;
        drop(db);
        f(&dicts)
    })
    .await
    .map_err(|_| fail(ErrorCode::Internal, "the dictionary query failed"))?;
    r.map_err(|e| Failure(core_api_error(&e)))
}

async fn lookup_handler(
    State(st): State<AppState>,
    params: Result<Query<LookupParams>, QueryRejection>,
) -> Result<axum::Json<LookupResult>, Failure> {
    let p = dict_params(params)?;
    let query = LookupQuery {
        text: p.q,
        lang: p.lang,
        limit: p.limit.unwrap_or(DEFAULT_LIMIT) as usize,
        dicts: Vec::new(),
    };
    let r = with_dicts(st.paths, move |d| lookup::lookup(d, &query)).await?;
    Ok(axum::Json(r))
}

async fn suggest_handler(
    State(st): State<AppState>,
    params: Result<Query<SuggestParams>, QueryRejection>,
) -> Result<axum::Json<SuggestResult>, Failure> {
    let p = dict_params(params)?;
    let limit = p.limit.unwrap_or(DEFAULT_LIMIT) as usize;
    let (prefix, lang) = (p.q, p.lang);
    let q = prefix.clone();
    let suggestions = with_dicts(st.paths, move |d| lookup::suggest(d, &q, lang, limit)).await?;
    Ok(axum::Json(SuggestResult {
        prefix,
        suggestions,
    }))
}

/// Reads a JSON body: `Content-Type: application/json` (research R6), at most
/// [`MAX_BODY_BYTES`] (413), valid JSON of `T` (400).
fn json_body<T: DeserializeOwned>(
    headers: &HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Result<T, Failure> {
    let is_json = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .is_some_and(|m| m.trim().eq_ignore_ascii_case("application/json"));
    let body = body.map_err(|e| {
        if e.status() == StatusCode::PAYLOAD_TOO_LARGE {
            fail(
                ErrorCode::PayloadTooLarge,
                format!(
                    "the request body is larger than {} KiB",
                    MAX_BODY_BYTES / 1024
                ),
            )
        } else {
            invalid("could not read the request body")
        }
    })?;
    if !is_json {
        return Err(invalid(
            "send the body as JSON with `Content-Type: application/json`",
        ));
    }
    serde_json::from_slice(&body).map_err(|e| invalid(format!("invalid JSON body: {e}")))
}

async fn translate_handler(
    State(st): State<AppState>,
    Extension(start): Extension<RequestStart>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Result<Response, Failure> {
    let req: TranslateApiRequest = json_body(&headers, body)?;
    translate::validate_text(&req.text).map_err(|e| Failure(core_api_error(&e)))?;
    let stream = req.stream || sse::accepts_event_stream(&headers);
    generate(st, start, JobRequest::Translate(req), stream).await
}

async fn explain_handler(
    State(st): State<AppState>,
    Extension(start): Extension<RequestStart>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Result<Response, Failure> {
    let req: ExplainApiRequest = json_body(&headers, body)?;
    explain::validate(&req.word, req.context.as_deref())
        .map_err(|e| Failure(core_api_error(&e)))?;
    let stream = req.stream || sse::accepts_event_stream(&headers);
    generate(st, start, JobRequest::Explain(req), stream).await
}

/// Queues a generation and answers with its result or its event stream. A `busy` answer
/// comes before any stream starts, as a plain 503 with `Retry-After`. Logs the request
/// itself, as `499` when the client leaves first.
async fn generate(
    st: AppState,
    start: RequestStart,
    job: JobRequest,
    stream: bool,
) -> Result<Response, Failure> {
    let mut entry = LogEntry::new(st.log.clone(), start.op, start.started);
    let logged = |mut res: Response| {
        res.extensions_mut().insert(LoggedByBody);
        Ok(res)
    };
    let handle = match st.worker.submit(job).await {
        Ok(h) => h,
        Err(e) => {
            entry.finish(e.code.http_status(), None);
            return logged(Failure(e).into_response());
        }
    };
    if stream {
        return logged(sse::response(handle, entry));
    }
    let res = match handle.finish(|_| {}).await {
        Ok(out) => {
            entry.finish(200, Some(out.model()));
            match &out {
                JobOutput::Translate(t) => axum::Json(t).into_response(),
                JobOutput::Explain(e) => axum::Json(e).into_response(),
            }
        }
        Err(e) => {
            entry.finish(e.code.http_status(), None);
            Failure(e).into_response()
        }
    };
    logged(res)
}
