//! Wire types of the server API v1 (specs/003-home-server data-model.md §3,
//! contracts/http-api.md), shared by the server, the remote client and the MCP tools so they
//! cannot drift (constitution II, IV).
//!
//! Additive rule (FR-014): every response type ignores unknown fields when read, unknown
//! error codes read as [`ErrorCode::Internal`] and unknown operations as
//! [`Operation::Other`], so a client keeps working against a newer v1 server.

use serde::{Deserialize, Serialize};

use crate::CoreError;
use crate::dict::EntryHit;
use crate::lang::Lang;
use crate::llm::LlmError;
use crate::llm::explain::Explanation;
use crate::phrase::Group;
use crate::phrase::bank::FunctionInfo;
use crate::write::{Audience, Finding, Intent, MainMessage, Place, Summary, Tone};

/// The API version this build speaks (`/v1`).
pub const API_VERSION: u32 = 1;

/// Request body limit of the HTTP API (research R5). 100,000 characters, the longest text, take
/// 300 KB in Chinese, and 600 KB in Russian or Chinese when a client writes them as `\u…`.
pub const MAX_BODY_BYTES: usize = 1024 * 1024;

/// An operation a server offers, as listed in `info.operations`. `info` and `health` are
/// always offered and never listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    Lookup,
    Suggest,
    Translate,
    Explain,
    WriteCheck,
    WriteWordings,
    /// `POST /v1/write/sections` (specs/010-long-texts).
    WriteSections,
    /// `POST /v1/text/…` (specs/011-text-structure).
    TextStructure,
    TextRepair,
    TextBreaks,
    /// `POST /v1/phrase` and `GET /v1/phrase/functions` (specs/009-phrase-finder).
    Phrase,
    /// An operation of a newer server this build does not know.
    #[serde(other)]
    Other,
}

impl Operation {
    /// Every operation of this version, in display order.
    pub const ALL: [Operation; 11] = [
        Operation::Lookup,
        Operation::Suggest,
        Operation::Translate,
        Operation::Explain,
        Operation::WriteCheck,
        Operation::WriteWordings,
        Operation::WriteSections,
        Operation::Phrase,
        Operation::TextStructure,
        Operation::TextRepair,
        Operation::TextBreaks,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Operation::Lookup => "lookup",
            Operation::Suggest => "suggest",
            Operation::Translate => "translate",
            Operation::Explain => "explain",
            Operation::WriteCheck => "write_check",
            Operation::WriteWordings => "write_wordings",
            Operation::WriteSections => "write_sections",
            Operation::Phrase => "phrase",
            Operation::TextStructure => "text_structure",
            Operation::TextRepair => "text_repair",
            Operation::TextBreaks => "text_breaks",
            Operation::Other => "other",
        }
    }
}

/// `GET /v1/health`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Health {
    pub status: String,
    pub server_version: String,
    pub api_version: u32,
}

/// The generation engine behind a backend.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EngineInfo {
    /// `local` or `ollama`.
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// A model a backend can use, with its roles (`explain`, `translate`, `lang:zh`, …).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelRole {
    pub id: String,
    pub name: String,
    /// `general` or `translation`.
    pub kind: String,
    pub roles: Vec<String>,
}

/// An installed dictionary as `info` lists it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DictInfo {
    pub id: String,
    pub name: String,
    pub langs: Vec<String>,
    pub license: Option<String>,
    pub entries: u64,
}

/// What a backend offers (data-model.md §3 BackendInfo).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BackendInfo {
    pub engine: EngineInfo,
    pub models: Vec<ModelRole>,
    pub languages: Vec<Lang>,
    pub dictionaries: Vec<DictInfo>,
    pub operations: Vec<Operation>,
    /// What the operations can do beyond 008 (specs/010-long-texts R11): `write_long`,
    /// `write_only`, `write_sections`, and since 011 `write_paragraphs`, `write_languages` and
    /// `text`. Missing from older servers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub features: Vec<String>,
}

/// `info.features` of this version.
pub const FEATURES: [&str; 6] = [
    "write_long",
    "write_only",
    "write_sections",
    "write_paragraphs",
    "write_languages",
    "text",
];

/// `GET /v1/info`: versions plus [`BackendInfo`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ServerInfo {
    pub server_version: String,
    pub api_version: u32,
    #[serde(flatten)]
    pub backend: BackendInfo,
}

/// `GET /v1/dict/lookup` query.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LookupParams {
    pub q: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lang: Option<Lang>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

/// `GET /v1/dict/suggest` query.
pub type SuggestParams = LookupParams;

/// `GET /v1/dict/suggest` response (= `offlinegloss suggest --json`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SuggestResult {
    pub prefix: String,
    pub suggestions: Vec<String>,
}

/// `POST /v1/translate`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TranslateApiRequest {
    pub text: String,
    /// Target language; default the backend's `translate.target`.
    #[serde(default)]
    pub to: Option<Lang>,
    /// Source language; detected when absent.
    #[serde(default)]
    pub from: Option<Lang>,
    /// An installed model id (like `--model`).
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub stream: bool,
}

/// `POST /v1/translate` response (= `translate --json`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TranslateResult {
    pub text: String,
    pub from: Lang,
    pub to: Lang,
    pub detected: bool,
    pub model: String,
    pub model_reason: String,
    #[serde(default)]
    pub notes: Vec<String>,
    pub parts: u32,
    pub ms: u64,
}

/// `POST /v1/explain`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExplainApiRequest {
    pub word: String,
    #[serde(default)]
    pub context: Option<String>,
    /// Language of the explanation; default the backend's `explain.lang`.
    #[serde(default)]
    pub lang: Option<Lang>,
    /// Language of the word; detected when absent.
    #[serde(default)]
    pub from: Option<Lang>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub stream: bool,
}

/// `POST /v1/explain` response (= `explain --json`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExplainResult {
    #[serde(flatten)]
    pub explanation: Explanation,
    pub model_reason: String,
    #[serde(default)]
    pub notes: Vec<String>,
}

/// `POST /v1/write/wordings` (specs/008-writing-assistant contracts/http-api.md).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WordingsRequest {
    pub text: String,
    /// Characters from 0, `end` exclusive.
    pub start: usize,
    pub end: usize,
    /// What is wrong with the place.
    #[serde(default)]
    pub problem: Option<String>,
    /// The place lacks a fact that only the writer knows: wordings without a placeholder
    /// for it are left out.
    #[serde(default)]
    pub needs_fact: bool,
    #[serde(default)]
    pub audience: Option<Audience>,
    /// The kind of file (specs/011-text-structure FR-025).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<crate::structure::Format>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub stream: bool,
}

/// `POST /v1/text/structure`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextRequest {
    pub text: String,
    /// The kind of file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<crate::structure::Format>,
}

/// `POST /v1/text/repair`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepairRequest {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<crate::structure::Format>,
    /// Changes to leave out: ids of an earlier answer for the same text, or kinds.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refuse: Vec<String>,
}

/// `POST /v1/text/breaks`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BreaksRequest {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<crate::structure::Format>,
    /// Only the places in these paragraphs, by number or range; empty: in all.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paragraphs: Vec<crate::structure::ParagraphChoice>,
}

/// The paragraphs of a text (= `text structure --json`; specs/011-text-structure). Positions
/// are characters from 0, `end` exclusive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StructureResult {
    pub chars: usize,
    /// The language most of the text is in.
    pub lang: String,
    /// It looks like raw OCR output; `text repair` can help.
    #[serde(default)]
    pub looks_raw: bool,
    pub headings: Vec<HeadingInfo>,
    pub paragraphs: Vec<ParagraphInfo>,
}

/// Places where new paragraphs could start (= `text breaks --json`; specs/011-text-structure).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BreaksResult {
    pub lang: String,
    pub breaks: Vec<crate::structure::Break>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeadingInfo {
    pub text: String,
    pub start: usize,
    pub end: usize,
}

/// A paragraph, a whole list or a quotation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParagraphInfo {
    /// From 1; the same number in every command.
    pub number: usize,
    pub kind: crate::structure::ParagraphKind,
    pub start: usize,
    pub end: usize,
    pub chars: usize,
    /// Sentences, or items of a list.
    pub sentences: usize,
    pub first_words: String,
    /// The nearest heading above.
    pub heading: Option<String>,
    /// Null when its language is not supported.
    pub lang: Option<String>,
    /// The border was not in the text.
    pub assumed: bool,
}

/// Its answer (= `write wordings --json`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WordingsResult {
    /// What a suggestion replaces: the place of the request, widened to whole sentences.
    pub place: Place,
    /// At most three; empty when there is no better wording.
    pub suggestions: Vec<String>,
    pub model: String,
    pub model_reason: String,
    #[serde(default)]
    pub notes: Vec<String>,
    pub ms: u64,
}

/// State in a `status` event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoadState {
    Loading,
    Loaded,
    #[serde(other)]
    Other,
}

/// `status` event: the model is being loaded (with progress 0–1 where known) or is loaded.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StatusEvent {
    pub state: LoadState,
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<f32>,
}

/// `meta` event: the model chosen for the request, why, and fallback notes (FR-017).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MetaEvent {
    pub model: String,
    pub model_reason: String,
    #[serde(default)]
    pub notes: Vec<String>,
    /// The detected source language (translate) or word language (explain), when not given.
    #[serde(default)]
    pub detected_from: Option<Lang>,
}

/// `dictionary` event: the entries an explanation is based on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DictionaryEvent {
    pub entries: Vec<EntryHit>,
}

/// `delta` event: a piece of translated text.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeltaEvent {
    pub text: String,
}

/// `findings` event of a writing check (specs/008-writing-assistant contracts/http-api.md):
/// the rule findings first, then what each finished model request adds.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FindingsEvent {
    /// `rules`, `intent`, `parts`, `tone` or `grammar` (one event per batch of sentences).
    pub check: String,
    /// Only new findings, never those of earlier events.
    #[serde(deserialize_with = "crate::write::known_findings")]
    pub findings: Vec<Finding>,
    /// With `rules`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<Summary>,
    /// With `intent`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent: Option<Intent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent_proposed: Option<bool>,
    /// With `parts`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub main_message: Option<MainMessage>,
    /// With `tone`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone: Option<Tone>,
}

/// `phrases` event of a phrase search (specs/009-phrase-finder contracts/http-api.md): the
/// offline groups, sent first, before the model is waited for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PhrasesEvent {
    pub base_form: Option<String>,
    pub groups: Vec<Group>,
    #[serde(default)]
    pub hidden: usize,
    /// Offline checks that did not run (no thesaurus installed).
    #[serde(default)]
    pub skipped: Vec<crate::write::Skipped>,
}

/// `GET /v1/phrase/functions`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PhraseFunctions {
    pub functions: Vec<FunctionInfo>,
}

/// Events of a streamed request before the final result (research R4).
/// Order: `dictionary` (explain), `meta`, `status`… (when a model loads), `delta`…
/// (translate). A writing check sends `findings` (rules), `meta`, `status`…, `findings`…
/// (specs/008-writing-assistant). A phrase search sends `phrases`, then `meta` and `status`…
/// when the model is asked (specs/009-phrase-finder). The stream then ends with `done` (the result) or `error`.
#[derive(Debug, Clone, PartialEq)]
pub enum StreamEvent {
    Status(StatusEvent),
    Meta(MetaEvent),
    Dictionary(DictionaryEvent),
    Delta(DeltaEvent),
    Findings(Box<FindingsEvent>),
    /// The requests of a writing check read in parts (specs/010-long-texts).
    Plan(PlanEvent),
    Progress(ProgressEvent),
    /// The offline groups of a phrase search.
    Phrases(Box<PhrasesEvent>),
}

/// `plan`: sent once before the requests of a text read in parts (010 FR-020).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlanEvent {
    pub requests: usize,
    /// Tone parts.
    pub parts: usize,
    /// The kinds of request that will run, in their order.
    pub checks: Vec<String>,
    pub estimate_secs: u32,
}

/// `progress`: after each request of a text read in parts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProgressEvent {
    pub done: usize,
    pub requests: usize,
    pub check: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<usize>,
    /// The paragraph, where the text is read by paragraph.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paragraph: Option<usize>,
    pub remaining_secs: u32,
}

impl StreamEvent {
    /// The SSE event name.
    pub fn name(&self) -> &'static str {
        match self {
            StreamEvent::Status(_) => "status",
            StreamEvent::Meta(_) => "meta",
            StreamEvent::Dictionary(_) => "dictionary",
            StreamEvent::Delta(_) => "delta",
            StreamEvent::Findings(_) => "findings",
            StreamEvent::Plan(_) => "plan",
            StreamEvent::Progress(_) => "progress",
            StreamEvent::Phrases(_) => "phrases",
        }
    }

    /// The SSE `data` line.
    pub fn data(&self) -> String {
        let v = match self {
            StreamEvent::Status(e) => serde_json::to_string(e),
            StreamEvent::Meta(e) => serde_json::to_string(e),
            StreamEvent::Dictionary(e) => serde_json::to_string(e),
            StreamEvent::Delta(e) => serde_json::to_string(e),
            StreamEvent::Findings(e) => serde_json::to_string(e),
            StreamEvent::Plan(e) => serde_json::to_string(e),
            StreamEvent::Progress(e) => serde_json::to_string(e),
            StreamEvent::Phrases(e) => serde_json::to_string(e),
        };
        v.expect("event serializes")
    }

    /// Reads an event by SSE name; `None` for names this build does not know (additive
    /// rule) or data that does not parse.
    pub fn parse(name: &str, data: &str) -> Option<StreamEvent> {
        Some(match name {
            "status" => StreamEvent::Status(serde_json::from_str(data).ok()?),
            "meta" => StreamEvent::Meta(serde_json::from_str(data).ok()?),
            "dictionary" => StreamEvent::Dictionary(serde_json::from_str(data).ok()?),
            "delta" => StreamEvent::Delta(serde_json::from_str(data).ok()?),
            "findings" => StreamEvent::Findings(serde_json::from_str(data).ok()?),
            "plan" => StreamEvent::Plan(serde_json::from_str(data).ok()?),
            "progress" => StreamEvent::Progress(serde_json::from_str(data).ok()?),
            "phrases" => StreamEvent::Phrases(serde_json::from_str(data).ok()?),
            _ => return None,
        })
    }
}

/// Stable error codes (research R5). Unknown codes from a newer server read as `Internal`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    InvalidInput,
    Unauthorized,
    Forbidden,
    NotFound,
    PayloadTooLarge,
    ModelNeeded,
    EngineUnavailable,
    Memory,
    Busy,
    Cancelled,
    #[serde(other)]
    Internal,
}

impl ErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            ErrorCode::InvalidInput => "invalid_input",
            ErrorCode::Unauthorized => "unauthorized",
            ErrorCode::Forbidden => "forbidden",
            ErrorCode::NotFound => "not_found",
            ErrorCode::PayloadTooLarge => "payload_too_large",
            ErrorCode::ModelNeeded => "model_needed",
            ErrorCode::EngineUnavailable => "engine_unavailable",
            ErrorCode::Memory => "memory",
            ErrorCode::Busy => "busy",
            ErrorCode::Cancelled => "cancelled",
            ErrorCode::Internal => "internal",
        }
    }

    /// HTTP status (research R5); `cancelled` is 499, seen only in logs.
    pub fn http_status(self) -> u16 {
        match self {
            ErrorCode::InvalidInput => 400,
            ErrorCode::Unauthorized => 401,
            ErrorCode::Forbidden => 403,
            ErrorCode::NotFound => 404,
            ErrorCode::PayloadTooLarge => 413,
            ErrorCode::ModelNeeded
            | ErrorCode::EngineUnavailable
            | ErrorCode::Memory
            | ErrorCode::Busy => 503,
            ErrorCode::Cancelled => 499,
            ErrorCode::Internal => 500,
        }
    }
}

/// An API error: stable code, readable message, retry time for `busy`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[error("{message}")]
pub struct ApiError {
    pub code: ErrorCode,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_after: Option<u32>,
}

impl ApiError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            retry_after: None,
        }
    }
}

/// `{"error": {...}}`, the body of every error response and of the SSE `error` event.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ErrorBody {
    pub error: ApiError,
}

/// The one mapping from core errors to API errors (research R5). Messages never contain
/// request text: core error messages name models, limits and languages, not the input.
pub fn api_error(e: &LlmError) -> ApiError {
    let code = match e {
        LlmError::ModelNeeded(_) => ErrorCode::ModelNeeded,
        LlmError::InsufficientMemory { .. } | LlmError::EngineMemory(_) => ErrorCode::Memory,
        LlmError::EngineUnavailable(_) | LlmError::ServerTooOld(_) => ErrorCode::EngineUnavailable,
        LlmError::Cancelled => ErrorCode::Cancelled,
        LlmError::Api(a) => return a.clone(),
        LlmError::ModelLoad(_)
        | LlmError::InvalidOutput { .. }
        | LlmError::Engine(_)
        | LlmError::AnswerCut => ErrorCode::Internal,
        LlmError::ContextFull { .. } => ErrorCode::InvalidInput,
        LlmError::Core(c) => return core_api_error(c),
    };
    ApiError::new(code, e.to_string())
}

/// [`api_error`] for a [`CoreError`].
pub fn core_api_error(e: &CoreError) -> ApiError {
    let code = match e {
        CoreError::InvalidInput(_) | CoreError::Config(_) => ErrorCode::InvalidInput,
        CoreError::NotFound(_) => ErrorCode::NotFound,
        CoreError::Cancelled => ErrorCode::Cancelled,
        _ => ErrorCode::Internal,
    };
    ApiError::new(code, e.to_string())
}
