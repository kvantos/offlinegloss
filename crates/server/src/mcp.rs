//! The MCP tools (specs/003-home-server contracts/mcp-tools.md, research R8): `lookup`,
//! `suggest`, `translate`, `explain` and `info`, served over stdio by `offlinegloss mcp` and
//! over streamable HTTP at `/mcp` by `offlinegloss serve`.
//!
//! Every tool answers with `structuredContent` = the HTTP API response for the same request
//! and one short `text` rendering. Errors are tool results with `isError: true` and
//! `structuredContent: {"error": {code, message}}` (FR-023). Generations go through the
//! [`Worker`], so they run one at a time like on the HTTP API (research R3); dictionary
//! queries never wait for it.

use std::time::{Duration, Instant};

use offlinegloss_core::api::{
    ApiError, ErrorBody, ErrorCode, ExplainApiRequest, ExplainResult, LoadState, LookupParams,
    ServerInfo, StreamEvent, SuggestResult, TranslateApiRequest, TranslateResult,
};
use offlinegloss_core::dict::render::entry_to_text;
use offlinegloss_core::dict::{EntryHit, LookupResult, MatchKind};
use offlinegloss_core::lang::Lang;
use offlinegloss_core::llm::explain::{self, ExplanationBody};
use offlinegloss_core::llm::translate;
use offlinegloss_core::paths::Paths;
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{
    CallToolResult, ContentBlock, Implementation, InitializeResult, ProgressNotificationParam,
    ServerCapabilities,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData as McpError, RoleServer, ServerHandler, tool, tool_handler, tool_router};
use serde::Deserialize;
use serde::Serialize;

use crate::ops;
use crate::worker::{JobMessage, JobOutput, JobRequest, Worker, shutting_down_error};

/// How often a long tool call reports progress at most.
const PROGRESS_EVERY: Duration = Duration::from_millis(250);

/// `lookup` and `suggest` arguments.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct DictArgs {
    /// The word or phrase (1–200 characters): Chinese characters, pinyin with or without
    /// tones, Russian or English. For `suggest`, the beginning of a word.
    pub q: String,
    /// Treat `q` as this language and search only its dictionaries (default: detected).
    #[schemars(extend("enum" = ["zh", "en", "ru"]))]
    pub lang: Option<String>,
    /// Most results (1–50, default 10).
    pub limit: Option<u32>,
}

/// `translate` arguments.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct TranslateArgs {
    /// The text to translate (at most 10,000 characters).
    pub text: String,
    /// Target language.
    #[schemars(extend("enum" = ["zh", "en", "ru"]))]
    pub to: String,
    /// Source language (default: detected).
    #[schemars(extend("enum" = ["zh", "en", "ru"]))]
    pub from: Option<String>,
    /// An installed model id to use instead of the configured one.
    pub model: Option<String>,
}

/// `explain` arguments.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ExplainArgs {
    /// The word or short phrase (at most 100 characters).
    pub word: String,
    /// The sentence the word appeared in (at most 1,000 characters); makes the explanation
    /// fit this use.
    pub context: Option<String>,
    /// Language of the explanation (default: the user's setting).
    #[schemars(extend("enum" = ["zh", "en", "ru"]))]
    pub lang: Option<String>,
    /// Language of the word (default: detected).
    #[schemars(extend("enum" = ["zh", "en", "ru"]))]
    pub from: Option<String>,
    /// An installed model id to use instead of the configured one.
    pub model: Option<String>,
}

/// The tool server: one per MCP session, all sharing one [`Worker`].
#[derive(Clone)]
pub struct Tools {
    worker: Worker,
    paths: Paths,
    tool_router: ToolRouter<Self>,
}

#[tool_router]
impl Tools {
    pub fn new(worker: Worker, paths: Paths) -> Self {
        Self {
            worker,
            paths,
            tool_router: Self::tool_router(),
        }
    }

    #[tool(
        description = "Look up a Chinese, English or Russian word in the user's offline \
                       dictionaries (CC-CEDICT, Wiktionary). Finds inflected forms (книгами → \
                       книга) and pinyin without tones (tushuguan → 图书馆). Fast; no model \
                       needed.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn lookup(
        &self,
        Parameters(a): Parameters<DictArgs>,
    ) -> Result<CallToolResult, McpError> {
        let r = match dict_params(a) {
            Ok(p) => ops::lookup(self.paths.clone(), p).await,
            Err(e) => Err(e),
        };
        Ok(answer(r, lookup_text))
    }

    #[tool(
        description = "Complete the beginning of a word from the user's offline dictionaries \
                       (headwords that start with it). Fast; no model needed.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn suggest(
        &self,
        Parameters(a): Parameters<DictArgs>,
    ) -> Result<CallToolResult, McpError> {
        let r = match dict_params(a) {
            Ok(p) => ops::suggest(self.paths.clone(), p).await,
            Err(e) => Err(e),
        };
        Ok(answer(r, suggest_text))
    }

    #[tool(
        description = "Translate text between Chinese, English and Russian with the user's own \
                       language model (offline, on this machine or the user's home server). \
                       Slow: seconds to minutes for long texts. Returns the translation and \
                       the model used.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn translate(
        &self,
        Parameters(a): Parameters<TranslateArgs>,
        ctx: RequestContext<RoleServer>,
    ) -> Result<CallToolResult, McpError> {
        let req = match translate_request(a) {
            Ok(r) => r,
            Err(e) => return Ok(failure(e)),
        };
        let r = self.generate(JobRequest::Translate(req), &ctx).await;
        Ok(answer(
            r.map(|o| match o {
                JobOutput::Translate(t) => t,
                JobOutput::Explain(_) => unreachable!("a translate job answers with a translation"),
            }),
            translate_text,
        ))
    }

    #[tool(
        description = "Explain a Chinese, English or Russian word, ideally in the sentence it \
                       appeared in: dictionary entries from the user's offline dictionaries, \
                       then an explanation by the user's own language model (lemma, part of \
                       speech, meaning in this sentence, senses, examples). Slow: seconds.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn explain(
        &self,
        Parameters(a): Parameters<ExplainArgs>,
        ctx: RequestContext<RoleServer>,
    ) -> Result<CallToolResult, McpError> {
        let req = match explain_request(a) {
            Ok(r) => r,
            Err(e) => return Ok(failure(e)),
        };
        let r = self.generate(JobRequest::Explain(req), &ctx).await;
        Ok(answer(
            r.map(|o| match o {
                JobOutput::Explain(e) => *e,
                JobOutput::Translate(_) => {
                    unreachable!("an explain job answers with an explanation")
                }
            }),
            explain_text,
        ))
    }

    #[tool(
        description = "What this OfflineGloss offers: engine, models with their roles, \
                       languages, installed dictionaries and operations.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn info(&self) -> Result<CallToolResult, McpError> {
        Ok(answer(ops::info(&self.worker).await, info_text))
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for Tools {
    fn get_info(&self) -> InitializeResult {
        InitializeResult::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new(
                "offlinegloss",
                env!("CARGO_PKG_VERSION"),
            ))
            .with_instructions(
                "OfflineGloss: the user's offline dictionaries (Chinese, English, Russian) and \
                 their own language model for translations and word explanations. Use lookup \
                 and suggest freely; translate and explain take seconds.",
            )
    }
}

impl Tools {
    /// Runs a generation on the worker: waits for the model like an HTTP request (then
    /// `busy`), reports progress when the host gave a progress token, and stops when the
    /// host cancels the call.
    async fn generate(
        &self,
        job: JobRequest,
        ctx: &RequestContext<RoleServer>,
    ) -> Result<JobOutput, ApiError> {
        let cancelled = || ApiError::new(ErrorCode::Cancelled, "cancelled by the client");
        let mut handle = tokio::select! {
            h = self.worker.submit(job) => h?,
            () = ctx.ct.cancelled() => return Err(cancelled()),
        };
        let token = ctx.meta.get_progress_token();
        let mut progress = Progress::default();
        loop {
            // Dropping the handle on cancellation cancels the job (research R3).
            let m = tokio::select! {
                m = handle.next() => m,
                () = ctx.ct.cancelled() => return Err(cancelled()),
            };
            match m {
                Some(JobMessage::Event(ev)) => {
                    if let (Some(token), Some(message)) = (&token, progress.on(&ev)) {
                        let _ = ctx
                            .peer
                            .notify_progress(
                                ProgressNotificationParam::new(token.clone(), progress.steps)
                                    .with_message(message),
                            )
                            .await;
                    }
                }
                Some(JobMessage::Done(r)) => return r,
                None => return Err(shutting_down_error()),
            }
        }
    }
}

/// Progress messages from stream events, at most every [`PROGRESS_EVERY`].
#[derive(Default)]
struct Progress {
    steps: f64,
    last: Option<Instant>,
    /// The last message sent.
    sent: Option<String>,
    chars: usize,
}

impl Progress {
    fn on(&mut self, ev: &StreamEvent) -> Option<String> {
        let message = match ev {
            StreamEvent::Status(s) => match (s.state, s.progress) {
                (LoadState::Loading, Some(p)) => {
                    format!("loading {} ({:.0}%)", s.model, p * 100.0)
                }
                (LoadState::Loading, None) => format!("loading {}", s.model),
                _ => format!("{} loaded", s.model),
            },
            StreamEvent::Meta(m) => format!("using {}", m.model),
            StreamEvent::Dictionary(_) => "dictionary entries found".into(),
            StreamEvent::Delta(d) => {
                self.chars += d.text.chars().count();
                format!("{} characters translated", self.chars)
            }
            StreamEvent::Findings(f) => format!("{} checked", f.check),
        };
        // Load progress and text arrive many times a second: at most one message per
        // PROGRESS_EVERY, never the same one twice. The others always go out.
        let frequent = matches!(ev, StreamEvent::Delta(_))
            || matches!(ev, StreamEvent::Status(s) if s.state == LoadState::Loading);
        let due = !frequent
            || (self.last.is_none_or(|t| t.elapsed() >= PROGRESS_EVERY)
                && self.sent.as_deref() != Some(message.as_str()));
        if !due {
            return None;
        }
        self.steps += 1.0;
        self.last = Some(Instant::now());
        self.sent = Some(message.clone());
        Some(message)
    }
}

// ------------------------------------------------------------------ arguments

fn lang(field: &str, v: Option<String>) -> Result<Option<Lang>, ApiError> {
    v.filter(|s| !s.is_empty())
        .map(|s| {
            s.parse::<Lang>().map_err(|_| {
                ApiError::new(
                    ErrorCode::InvalidInput,
                    format!("{field}: unknown language '{s}' (use zh, en or ru)"),
                )
            })
        })
        .transpose()
}

fn dict_params(a: DictArgs) -> Result<LookupParams, ApiError> {
    Ok(LookupParams {
        lang: lang("lang", a.lang)?,
        q: a.q,
        limit: a.limit,
    })
}

fn translate_request(a: TranslateArgs) -> Result<TranslateApiRequest, ApiError> {
    let to = lang("to", Some(a.to))?.ok_or_else(|| {
        ApiError::new(ErrorCode::InvalidInput, "to: the target language is needed")
    })?;
    let req = TranslateApiRequest {
        to: Some(to),
        from: lang("from", a.from)?,
        text: a.text,
        model: a.model,
        stream: false,
    };
    translate::validate_text(&req.text).map_err(|e| prefixed("text", &e))?;
    Ok(req)
}

fn explain_request(a: ExplainArgs) -> Result<ExplainApiRequest, ApiError> {
    let req = ExplainApiRequest {
        lang: lang("lang", a.lang)?,
        from: lang("from", a.from)?,
        word: a.word,
        context: a.context,
        model: a.model,
        stream: false,
    };
    explain::validate(&req.word, req.context.as_deref())
        .map_err(|e| offlinegloss_core::api::core_api_error(&e))?;
    Ok(req)
}

/// A core validation error with the argument it is about in front.
fn prefixed(field: &str, e: &offlinegloss_core::CoreError) -> ApiError {
    let a = offlinegloss_core::api::core_api_error(e);
    ApiError {
        message: format!("{field}: {}", a.message),
        ..a
    }
}

// ------------------------------------------------------------------ results

/// `structuredContent` = the API response, plus its text rendering; or an error result.
fn answer<T: Serialize>(r: Result<T, ApiError>, text: fn(&T) -> String) -> CallToolResult {
    match r {
        Ok(v) => {
            let mut res = CallToolResult::success(vec![ContentBlock::text(text(&v))]);
            res.structured_content =
                Some(serde_json::to_value(&v).expect("API responses serialize"));
            res
        }
        Err(e) => failure(e),
    }
}

/// An error result: `isError`, `{"error": {code, message}}` and the message as text
/// (FR-023).
pub fn failure(e: ApiError) -> CallToolResult {
    let mut res = CallToolResult::error(vec![ContentBlock::text(format!(
        "error ({}): {}",
        e.code.as_str(),
        e.message
    ))]);
    res.structured_content =
        Some(serde_json::to_value(ErrorBody { error: e }).expect("errors serialize"));
    res
}

/// Dictionary entries as `offlinegloss lookup` prints them, without colors.
fn entries_text(hits: &[EntryHit]) -> String {
    let mut out = String::new();
    let mut forms = Vec::new();
    for h in hits {
        if let MatchKind::Form { form, tags } = &h.matched {
            let line = match tags {
                Some(t) => format!("{form} → {}  ({t})", h.entry.headword),
                None => format!("{form} → {}", h.entry.headword),
            };
            if !forms.contains(&line) {
                out.push_str(&line);
                out.push('\n');
                forms.push(line);
            }
        }
    }
    let mut current: Option<&str> = None;
    for h in hits {
        if current != Some(h.dict_id.as_str()) {
            out.push_str(&format!("── {} ──\n", h.dict_name));
            current = Some(&h.dict_id);
        }
        let text = entry_to_text(&h.entry);
        out.push_str(text.trim_end());
        out.push('\n');
    }
    out
}

fn lookup_text(r: &LookupResult) -> String {
    if r.hits.is_empty() {
        let mut s = format!(
            "No entries for '{}' in the installed dictionaries.",
            r.query
        );
        if !r.suggestions.is_empty() {
            s.push_str(&format!(" Did you mean: {}?", r.suggestions.join(", ")));
        }
        return s;
    }
    entries_text(&r.hits).trim_end().to_owned()
}

fn suggest_text(r: &SuggestResult) -> String {
    if r.suggestions.is_empty() {
        format!("No words start with '{}'.", r.prefix)
    } else {
        r.suggestions.join("\n")
    }
}

fn translate_text(t: &TranslateResult) -> String {
    format!("{}\n\n({}, {})", t.text, t.model, t.model_reason)
}

fn explain_text(r: &ExplainResult) -> String {
    let x = &r.explanation;
    let mut out = if x.dictionary.is_empty() {
        "Not in installed dictionaries.\n".to_owned()
    } else {
        entries_text(&x.dictionary)
    };
    out.push_str(&format!("── AI explanation ({}) ──\n", x.model_id));
    match &x.body {
        ExplanationBody::Structured(s) => {
            out.push_str(&format!("{} ({})", s.lemma, s.pos));
            if let Some(p) = &s.pronunciation {
                out.push_str(&format!("  {p}"));
            }
            out.push('\n');
            if let Some(m) = &s.meaning_in_context {
                out.push_str(&format!("In this sentence: {m}\n"));
            }
            out.push_str("Senses:\n");
            for (i, sense) in s.senses.iter().enumerate() {
                out.push_str(&format!("  {}. {sense}\n", i + 1));
            }
            if !s.examples.is_empty() {
                out.push_str("Examples:\n");
                for e in &s.examples {
                    out.push_str(&format!("  {} — {}\n", e.source, e.translation));
                }
            }
            if let Some(n) = s.notes.as_deref().filter(|n| !n.is_empty()) {
                out.push_str(&format!("Notes: {n}\n"));
            }
        }
        ExplanationBody::Unstructured { text } => {
            out.push_str("(unstructured answer)\n");
            out.push_str(text);
            out.push('\n');
        }
    }
    if !x.backed_by_dictionary {
        out.push_str("(not backed by a dictionary)\n");
    }
    out.trim_end().to_owned()
}

fn info_text(i: &ServerInfo) -> String {
    let b = &i.backend;
    let list = |v: Vec<String>| {
        if v.is_empty() {
            "none".to_owned()
        } else {
            v.join(", ")
        }
    };
    let models = b
        .models
        .iter()
        .map(|m| {
            let roles: Vec<&str> = m
                .roles
                .iter()
                .map(|r| r.strip_prefix("lang:").unwrap_or(r))
                .collect();
            if roles.is_empty() {
                m.id.clone()
            } else {
                format!("{} ({})", m.id, roles.join(", "))
            }
        })
        .collect();
    format!(
        "OfflineGloss {} (API v{})\nEngine: {}\nModels: {}\nDictionaries: {}",
        i.server_version,
        i.api_version,
        b.engine.kind,
        list(models),
        list(b.dictionaries.iter().map(|d| d.id.clone()).collect())
    )
}

/// Serves the tools on stdin/stdout until stdin closes (`offlinegloss mcp`). Generations
/// run on their own [`Worker`] over `backend`, one at a time. Nothing but the protocol is
/// written to stdout.
pub async fn serve_stdio(
    backend: std::sync::Arc<dyn offlinegloss_core::backend::Backend>,
    paths: Paths,
    worker: crate::WorkerConfig,
) -> Result<(), String> {
    use rmcp::ServiceExt;
    let worker = Worker::start(backend, worker);
    let tools = Tools::new(worker.clone(), paths);
    let result = match tools.serve(rmcp::transport::stdio()).await {
        Ok(service) => service
            .waiting()
            .await
            .map(|_| ())
            .map_err(|e| e.to_string()),
        Err(e) => Err(e.to_string()),
    };
    worker.shutdown();
    result
}

#[cfg(test)]
mod tests {
    use offlinegloss_core::api::{DeltaEvent, StatusEvent};

    use super::*;

    fn loading(p: f32) -> StreamEvent {
        StreamEvent::Status(StatusEvent {
            state: LoadState::Loading,
            model: "m".into(),
            progress: Some(p),
        })
    }

    #[test]
    fn progress_is_throttled() {
        let mut p = Progress::default();
        assert_eq!(p.on(&loading(0.0)).as_deref(), Some("loading m (0%)"));
        // Within 250 ms: dropped, whatever the value.
        assert_eq!(p.on(&loading(0.5)), None);
        let delta = StreamEvent::Delta(DeltaEvent { text: "ab".into() });
        assert_eq!(p.on(&delta), None);
        // Status changes always go out.
        let loaded = StreamEvent::Status(StatusEvent {
            state: LoadState::Loaded,
            model: "m".into(),
            progress: None,
        });
        assert_eq!(p.on(&loaded).as_deref(), Some("m loaded"));
        assert_eq!(p.steps, 2.0);
        p.last = Some(Instant::now() - PROGRESS_EVERY);
        assert_eq!(p.on(&delta).as_deref(), Some("4 characters translated"));
        // The same message again is not repeated.
        p.last = Some(Instant::now() - PROGRESS_EVERY);
        assert_eq!(p.on(&loading(0.0)).as_deref(), Some("loading m (0%)"));
        p.last = Some(Instant::now() - PROGRESS_EVERY);
        assert_eq!(p.on(&loading(0.001)), None);
    }
}
