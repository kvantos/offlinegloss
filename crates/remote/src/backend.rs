//! An OfflineGloss server as a [`Backend`] (specs/003-home-server research R10): the CLI's
//! `translate`/`explain` and `offlinegloss mcp --server` send their requests here instead
//! of loading a model.
//!
//! The [`Backend`] trait is synchronous; requests run on a small runtime owned by the
//! backend and their events come back over a channel, so a `RemoteBackend` works from any
//! thread, inside an async runtime or not. Cancelling drops the response, which closes the
//! connection; the server then cancels the generation (FR-028).

use std::future::Future;
use std::time::Duration;

use offlinegloss_core::api::{
    ApiError, BackendInfo, ErrorBody, ErrorCode, ExplainApiRequest, ExplainResult, Health,
    Operation, ServerInfo, StreamEvent, TranslateApiRequest, TranslateResult, WordingsRequest,
    WordingsResult,
};
use offlinegloss_core::backend::Backend;
use offlinegloss_core::cancel::CancelFlag;
use offlinegloss_core::llm::LlmError;
use offlinegloss_core::phrase::{self, PhraseModelResult, PhraseQuery, PhraseResult};
use offlinegloss_core::settings::{MAX_QUEUE_WAIT_SECS, check_http_url};
use offlinegloss_core::structure::Format;
use offlinegloss_core::write::{
    Analysis, Category, CheckRequest, CheckResult, ModelRun, Part, Skipped,
};
use serde::de::DeserializeOwned;

use crate::RemoteError;

/// How long connecting to a server may take (research R10; SC-006).
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);

/// Time limit of `health` and `info`.
const SHORT_REQUEST: Duration = Duration::from_secs(10);

/// How often a waiting call looks at its cancel flag.
const CANCEL_POLL: Duration = Duration::from_millis(50);

/// Why a request to a server failed.
#[derive(Debug, Clone, PartialEq)]
pub enum ClientError {
    /// No connection (refused, timed out, name not resolved, …), with the reason.
    Unreachable(String),
    /// The server answered with an API error.
    Api(ApiError),
    /// The answer broke off or could not be read.
    Protocol(String),
    Cancelled,
}

/// A client of one OfflineGloss server.
pub struct RemoteBackend {
    /// `http(s)://host:port` without a trailing slash.
    base: String,
    /// `host:port`, as shown in headers and history.
    host_port: String,
    loopback: bool,
    token: Option<String>,
    client: reqwest::Client,
    rt: Option<tokio::runtime::Runtime>,
}

impl RemoteBackend {
    /// A client of the server at `url` (`http(s)://host[:port]`).
    pub fn new(url: &str, token: Option<&str>) -> Result<Self, RemoteError> {
        let url = url.trim().trim_end_matches('/');
        check_http_url("server", url)?;
        let parsed = reqwest::Url::parse(url).map_err(|e| {
            RemoteError::Core(offlinegloss_core::CoreError::Config(format!(
                "server: '{url}' is not a valid address: {e}"
            )))
        })?;
        // `[::1]` for IPv6 addresses.
        let host = parsed.host_str().unwrap_or_default().to_owned();
        let loopback = host.eq_ignore_ascii_case("localhost")
            || host
                .trim_start_matches('[')
                .trim_end_matches(']')
                .parse::<std::net::IpAddr>()
                .is_ok_and(|a| a.is_loopback());
        let port = parsed.port_or_known_default().unwrap_or(80);
        let client = reqwest::Client::builder()
            .user_agent(concat!("offlinegloss/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(CONNECT_TIMEOUT)
            // A request waits at most `server.queue_wait_secs` for the model; a stream
            // sends keep-alives every half second after that.
            .read_timeout(Duration::from_secs(MAX_QUEUE_WAIT_SECS + 30))
            .build()?;
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("offlinegloss-client")
            .enable_all()
            .build()
            .map_err(|e| RemoteError::Network(format!("cannot start the HTTP client: {e}")))?;
        Ok(Self {
            base: format!("{}://{}", parsed.scheme(), authority(url)),
            host_port: format!("{host}:{port}"),
            loopback,
            token: token.filter(|t| !t.is_empty()).map(str::to_owned),
            client,
            rt: Some(rt),
        })
    }

    /// The server's address as given, e.g. `http://192.168.1.20:7737`.
    pub fn url(&self) -> &str {
        &self.base
    }

    /// `host:port` of the server, e.g. `192.168.1.20:7737`.
    pub fn host_port(&self) -> &str {
        &self.host_port
    }

    /// Whether the token and texts travel unencrypted over the network: plain `http://` to
    /// a host other than this machine.
    pub fn unencrypted(&self) -> bool {
        self.base.starts_with("http://") && !self.loopback
    }

    /// `GET /v1/health` (no token needed).
    pub fn health(&self) -> Result<Health, ClientError> {
        self.get_json("/v1/health")
    }

    /// `GET /v1/info` (token needed).
    pub fn server_info(&self) -> Result<ServerInfo, ClientError> {
        self.get_json("/v1/info")
    }

    fn get_json<T: DeserializeOwned + Send + 'static>(&self, path: &str) -> Result<T, ClientError> {
        let req = self
            .request(reqwest::Method::GET, path)
            .timeout(SHORT_REQUEST);
        self.block(async move {
            let res = req.send().await.map_err(unreachable)?;
            if !res.status().is_success() {
                return Err(error_response(res).await);
            }
            let body = res.bytes().await.map_err(broken)?;
            serde_json::from_slice(&body)
                .map_err(|e| ClientError::Protocol(format!("unexpected answer: {e}")))
        })
    }

    fn request(&self, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        let req = self.client.request(method, format!("{}{path}", self.base));
        match &self.token {
            Some(t) => req.bearer_auth(t),
            None => req,
        }
    }

    fn handle(&self) -> &tokio::runtime::Handle {
        self.rt.as_ref().expect("runtime lives until drop").handle()
    }

    /// Runs `fut` on the client's runtime and waits for it.
    fn block<T: Send + 'static>(
        &self,
        fut: impl Future<Output = Result<T, ClientError>> + Send + 'static,
    ) -> Result<T, ClientError> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.handle().spawn(async move {
            let _ = tx.send(fut.await);
        });
        rx.recv()
            .unwrap_or_else(|_| Err(ClientError::Protocol("the request was dropped".into())))
    }

    /// Sends a streamed `POST` and passes its events to `on_event`; returns the `done`
    /// result. Cancelling drops the connection.
    fn stream<T: DeserializeOwned>(
        &self,
        path: &str,
        body: &impl serde::Serialize,
        cancel: &CancelFlag,
        on_event: &mut dyn FnMut(StreamEvent),
    ) -> Result<T, ClientError> {
        let req = self
            .request(reqwest::Method::POST, path)
            .header(reqwest::header::ACCEPT, "text/event-stream")
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(serde_json::to_vec(body).expect("requests serialize"));
        let (tx, rx) = std::sync::mpsc::channel::<Msg>();
        let task = self.handle().spawn(async move {
            let end = read_stream(req, &tx).await;
            let _ = tx.send(Msg::End(end));
        });
        let done = loop {
            if cancel.is_cancelled() {
                task.abort();
                return Err(ClientError::Cancelled);
            }
            match rx.recv_timeout(CANCEL_POLL) {
                Ok(Msg::Event(e)) => on_event(e),
                Ok(Msg::End(r)) => break r?,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(ClientError::Protocol("the request was dropped".into()));
                }
            }
        };
        serde_json::from_str(&done)
            .map_err(|e| ClientError::Protocol(format!("unexpected answer: {e}")))
    }

    /// [`ClientError`] → [`LlmError`] for `op`, with the CLI's wording (contracts/cli.md
    /// "translate / explain with a server"). An unreachable server is
    /// [`LlmError::EngineUnavailable`] (see [`is_unreachable`]); everything the server
    /// said is [`LlmError::Api`].
    fn llm_error(&self, e: ClientError, op: Operation) -> LlmError {
        match e {
            ClientError::Unreachable(_) => LlmError::EngineUnavailable(format!(
                "server {} is unreachable; {} needs the server or a local model (use --local)",
                self.base,
                match op {
                    Operation::Translate => "translating",
                    Operation::Explain => "explaining",
                    Operation::WriteCheck => "the AI check",
                    Operation::WriteWordings => "other wordings",
                    Operation::Phrase => "phrase search with the model",
                    _ => "this",
                }
            )),
            ClientError::Api(a) if a.code == ErrorCode::NotFound => match self.missing(op) {
                Some(m) => LlmError::Api(m),
                None => LlmError::Api(a),
            },
            ClientError::Api(a) => LlmError::Api(client_wording(a)),
            ClientError::Protocol(m) => LlmError::Api(ApiError::new(
                ErrorCode::EngineUnavailable,
                format!("the connection to the server {} broke off: {m}", self.base),
            )),
            ClientError::Cancelled => LlmError::Cancelled,
        }
    }

    /// After a `404` on an operation's path: the "does not offer" error when the server
    /// does not list `op` (an older server, research R10); `None` when it does (the 404
    /// was about something in the request, such as a model id).
    fn missing(&self, op: Operation) -> Option<ApiError> {
        if let Ok(info) = self.server_info()
            && info.backend.operations.contains(&op)
        {
            return None;
        }
        let version = self
            .health()
            .map_or_else(|_| "unknown version".to_owned(), |h| h.server_version);
        Some(ApiError::new(
            ErrorCode::EngineUnavailable,
            format!(
                "the server at {} (OfflineGloss {version}) does not offer {}; update \
                 OfflineGloss on the server",
                self.base,
                match op {
                    Operation::WriteCheck => "the AI writing check",
                    Operation::WriteWordings => "other wordings",
                    Operation::Phrase => "phrase search",
                    op => op.as_str(),
                }
            ),
        ))
    }
}

impl Drop for RemoteBackend {
    fn drop(&mut self) {
        // Dropping a runtime inside another one panics; this never blocks.
        if let Some(rt) = self.rt.take() {
            rt.shutdown_background();
        }
    }
}

/// Whether `e` from a [`RemoteBackend`] means the server could not be reached.
pub fn is_unreachable(e: &LlmError) -> bool {
    matches!(e, LlmError::EngineUnavailable(_))
}

/// The message of the "wrong token" error (contracts/cli.md `server check`).
pub const TOKEN_HINT: &str = "the server refused the token: run `offlinegloss server token` on \
                              the server and set it with `offlinegloss config set remote.token \
                              <TOKEN>`";

/// Messages a client user can act on for errors the server words for API users.
pub fn client_wording(a: ApiError) -> ApiError {
    match a.code {
        ErrorCode::Unauthorized => ApiError::new(a.code, TOKEN_HINT),
        ErrorCode::Busy => ApiError {
            message: format!(
                "the server is busy; try again in {} seconds",
                a.retry_after.unwrap_or(5)
            ),
            ..a
        },
        _ => a,
    }
}

impl Backend for RemoteBackend {
    fn info(&self) -> Result<BackendInfo, LlmError> {
        self.server_info()
            .map(|i| i.backend)
            .map_err(|e| self.llm_error(e, Operation::Other))
    }

    fn translate(
        &self,
        req: &TranslateApiRequest,
        cancel: &CancelFlag,
        on_event: &mut dyn FnMut(StreamEvent),
    ) -> Result<TranslateResult, LlmError> {
        let body = TranslateApiRequest {
            stream: true,
            ..req.clone()
        };
        self.stream("/v1/translate", &body, cancel, on_event)
            .map_err(|e| self.llm_error(e, Operation::Translate))
    }

    fn explain(
        &self,
        req: &ExplainApiRequest,
        cancel: &CancelFlag,
        on_event: &mut dyn FnMut(StreamEvent),
    ) -> Result<ExplainResult, LlmError> {
        let body = ExplainApiRequest {
            stream: true,
            ..req.clone()
        };
        self.stream("/v1/explain", &body, cancel, on_event)
            .map_err(|e| self.llm_error(e, Operation::Explain))
    }

    /// Asks for the model part only: the rules run where the text is (FR-036).
    fn write_analyze(
        &self,
        req: &CheckRequest,
        cancel: &CancelFlag,
        on_event: &mut dyn FnMut(StreamEvent),
    ) -> Result<(Analysis, ModelRun), LlmError> {
        self.has_features(req)?;
        let mut body = CheckRequest {
            parts: vec![Part::Model],
            stream: true,
            ..req.clone()
        };
        // Servers before 011 do not know this name. It is a rule, so the model part does the
        // same with the category it belongs to.
        for c in body.only.iter_mut().flatten() {
            if *c == Category::LongParagraph {
                *c = Category::LongSentence;
            }
        }
        self.stream::<serde_json::Value>("/v1/write/check", &body, cancel, on_event)
            .and_then(analysis)
            .map_err(|e| self.llm_error(e, Operation::WriteCheck))
    }

    fn write_wordings(
        &self,
        req: &WordingsRequest,
        cancel: &CancelFlag,
        on_event: &mut dyn FnMut(StreamEvent),
    ) -> Result<WordingsResult, LlmError> {
        // An older server would read the marks of an Org file as words.
        if req.format == Some(Format::Org) {
            self.needs(&["write_paragraphs"])?;
        }
        let body = WordingsRequest {
            stream: true,
            ..req.clone()
        };
        self.stream("/v1/write/wordings", &body, cancel, on_event)
            .map_err(|e| self.llm_error(e, Operation::WriteWordings))
    }

    /// Asks for the model part only: the offline part runs where the thesaurus is
    /// (specs/009-phrase-finder FR-021).
    fn phrase_model(
        &self,
        req: &PhraseQuery,
        cancel: &CancelFlag,
        on_event: &mut dyn FnMut(StreamEvent),
    ) -> Result<PhraseModelResult, LlmError> {
        let body = PhraseQuery {
            parts: vec![phrase::Part::Model],
            stream: true,
            ..req.clone()
        };
        self.stream::<PhraseResult>("/v1/phrase", &body, cancel, on_event)
            .and_then(|r| {
                let model = r.model.ok_or_else(|| {
                    ClientError::Protocol("unexpected answer: no result of the model".into())
                })?;
                Ok(PhraseModelResult {
                    groups: r.groups,
                    skipped: r.skipped,
                    model,
                })
            })
            .map_err(|e| self.llm_error(e, Operation::Phrase))
    }
}

impl RemoteBackend {
    /// A check that needs what servers before 010 cannot do is refused before it is sent:
    /// they would cut it short or ignore the choice (specs/010-long-texts R11).
    fn has_features(&self, req: &CheckRequest) -> Result<(), LlmError> {
        let mut needed = Vec::new();
        if req.text.chars().count() > offlinegloss_core::write::analyze::SINGLE_REQUEST_CHARS {
            needed.push("write_long");
        }
        if req.only.is_some() {
            needed.push("write_only");
        }
        if !req.sections.is_empty() {
            needed.push("write_sections");
        }
        if !req.paragraphs.is_empty() || req.format == Some(Format::Org) {
            needed.push("write_paragraphs");
        }
        self.needs(&needed)
    }

    /// Whether the server names all of these features.
    fn needs(&self, needed: &[&str]) -> Result<(), LlmError> {
        if needed.is_empty() {
            return Ok(());
        }
        // Unreachable: the check itself says so.
        let Ok(info) = self.server_info() else {
            return Ok(());
        };
        if needed
            .iter()
            .all(|f| info.backend.features.iter().any(|g| g == f))
        {
            return Ok(());
        }
        Err(LlmError::ServerTooOld(
            "the server is older than this client; update it to check long texts or Org \
             files, or to choose checks, sections or paragraphs"
                .into(),
        ))
    }
}

/// The model part in the answer of `/v1/write/check`.
fn analysis(answer: serde_json::Value) -> Result<(Analysis, ModelRun), ClientError> {
    let sent = answer["findings"].as_array().map_or(0, Vec::len);
    let r: CheckResult = serde_json::from_value(answer)
        .map_err(|e| ClientError::Protocol(format!("unexpected answer: {e}")))?;
    let (Some(intent), Some(model)) = (r.intent, r.model) else {
        return Err(ClientError::Protocol(
            "unexpected answer: no result of the model".into(),
        ));
    };
    let mut skipped = r.summary.skipped;
    let unknown = sent - r.findings.len();
    if unknown > 0 {
        skipped.push(Skipped {
            check: "other".into(),
            reason: format!(
                "the server sent {unknown} finding(s) of a kind this version does not know; \
                 update OfflineGloss here"
            ),
        });
    }
    let analysis = Analysis {
        intent,
        intent_proposed: r.intent_proposed,
        audience: r.audience,
        main_message: r.main_message,
        tone: r.tone,
        findings: r.findings,
        skipped,
        answers: Vec::new(),
        not_run: r.summary.not_run,
        not_read: r.summary.not_read,
        sections: r.summary.sections,
    };
    Ok((analysis, model))
}

enum Msg {
    Event(StreamEvent),
    /// The `done` data, or why there is none.
    End(Result<String, ClientError>),
}

/// Sends `req` and reads its event stream, passing events to `tx`, until `done` or `error`.
async fn read_stream(
    req: reqwest::RequestBuilder,
    tx: &std::sync::mpsc::Sender<Msg>,
) -> Result<String, ClientError> {
    let mut res = req.send().await.map_err(unreachable)?;
    if !res.status().is_success() {
        return Err(error_response(res).await);
    }
    let mut buf: Vec<u8> = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(broken)? {
        buf.extend(chunk.iter().filter(|&&b| b != b'\r'));
        while let Some(end) = buf.windows(2).position(|w| w == b"\n\n") {
            let block: Vec<u8> = buf.drain(..end + 2).collect();
            let block = String::from_utf8_lossy(&block);
            let (name, data) = parse_block(&block);
            match name.as_deref() {
                Some("done") => return Ok(data),
                Some("error") => {
                    // The inner object of an error body (contracts/http-api.md).
                    return Err(match serde_json::from_str::<ApiError>(&data) {
                        Ok(a) => ClientError::Api(a),
                        Err(e) => ClientError::Protocol(format!("unreadable error: {e}")),
                    });
                }
                Some(n) => {
                    if let Some(ev) = StreamEvent::parse(n, &data) {
                        let _ = tx.send(Msg::Event(ev));
                    }
                }
                // Comments (keep-alives) and blocks without a name.
                None => {}
            }
        }
    }
    Err(ClientError::Protocol(
        "the server closed the connection before the answer was complete".into(),
    ))
}

/// The `event` name and the joined `data` lines of one SSE block.
fn parse_block(block: &str) -> (Option<String>, String) {
    let mut name = None;
    let mut data: Vec<&str> = Vec::new();
    for line in block.lines() {
        if let Some(v) = line.strip_prefix("event:") {
            name = Some(v.trim_start().to_owned());
        } else if let Some(v) = line.strip_prefix("data:") {
            data.push(v.strip_prefix(' ').unwrap_or(v));
        }
    }
    (name, data.join("\n"))
}

/// The API error in a non-2xx answer.
async fn error_response(res: reqwest::Response) -> ClientError {
    let status = res.status().as_u16();
    let body = res.bytes().await.unwrap_or_default();
    match serde_json::from_slice::<ErrorBody>(&body) {
        Ok(b) => ClientError::Api(b.error),
        Err(_) => ClientError::Api(ApiError::new(
            match status {
                401 => ErrorCode::Unauthorized,
                404 => ErrorCode::NotFound,
                _ => ErrorCode::Internal,
            },
            format!("the server answered HTTP {status}"),
        )),
    }
}

fn unreachable(e: reqwest::Error) -> ClientError {
    ClientError::Unreachable(chain(&e))
}

fn broken(e: reqwest::Error) -> ClientError {
    ClientError::Protocol(chain(&e))
}

/// The innermost reason of a reqwest error ("Connection refused (os error 111)"), which
/// says more than its generic top-level message.
fn chain(e: &reqwest::Error) -> String {
    let mut last: &dyn std::error::Error = e;
    while let Some(s) = last.source() {
        last = s;
    }
    if e.is_timeout() {
        "timed out".into()
    } else {
        last.to_string()
    }
}

/// `host[:port]` of an `http(s)://` address as written (path dropped).
fn authority(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    rest.split(['/', '?', '#']).next().unwrap_or(rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        let b = RemoteBackend::new("http://192.168.1.20:7737/", Some("t")).unwrap();
        assert_eq!(b.url(), "http://192.168.1.20:7737");
        assert_eq!(b.host_port(), "192.168.1.20:7737");
        assert!(b.unencrypted());
        let b = RemoteBackend::new("https://desk.example.ts.net", None).unwrap();
        assert_eq!(b.host_port(), "desk.example.ts.net:443");
        assert!(!b.unencrypted());
        for local in [
            "http://127.0.0.1:7737",
            "http://localhost:7737",
            "http://[::1]:7737",
        ] {
            let b = RemoteBackend::new(local, None).unwrap();
            assert!(!b.unencrypted(), "{local}");
        }
        assert_eq!(
            RemoteBackend::new("http://[::1]:7737", None)
                .unwrap()
                .host_port(),
            "[::1]:7737"
        );
        assert!(RemoteBackend::new("ftp://x", None).is_err());
        assert!(RemoteBackend::new("192.168.1.20:7737", None).is_err());
    }

    #[test]
    fn sse_blocks() {
        assert_eq!(
            parse_block("event: delta\ndata: {\"text\":\"a\"}\n\n"),
            (Some("delta".into()), "{\"text\":\"a\"}".into())
        );
        assert_eq!(parse_block(": keep-alive\n\n"), (None, String::new()));
        assert_eq!(
            parse_block("event:x\ndata:1\ndata: 2\n"),
            (Some("x".into()), "1\n2".into())
        );
    }

    #[test]
    fn client_messages() {
        let busy = ApiError {
            retry_after: Some(5),
            ..ApiError::new(ErrorCode::Busy, "the model is busy")
        };
        assert_eq!(
            client_wording(busy).message,
            "the server is busy; try again in 5 seconds"
        );
        let unauth = client_wording(ApiError::new(ErrorCode::Unauthorized, "x"));
        assert!(unauth.message.contains("offlinegloss server token"));
    }
}
