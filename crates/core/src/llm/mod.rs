//! Local AI translation and word explanation (specs/002-local-llm): engine trait, prompts,
//! grammar, parsing, chunking, memory check, model catalog and registry, evaluation.
//! No llama.cpp or HTTP dependency here (constitution II).

pub mod catalog;
pub mod eval;
pub mod explain;
pub mod gguf;
pub mod grammar;
pub mod install;
pub mod memory;
pub mod prompt;
pub mod registry;
pub mod service;
pub mod translate;

use serde::{Deserialize, Serialize};

use crate::CoreError;
use crate::cancel::CancelFlag;

/// Author of a chat message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    System,
    User,
    Assistant,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::System => "system",
            Role::User => "user",
            Role::Assistant => "assistant",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: Role,
    pub content: String,
}

impl ChatMessage {
    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: Role::System,
            content: content.into(),
        }
    }
    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: Role::User,
            content: content.into(),
        }
    }
    pub fn assistant(content: impl Into<String>) -> Self {
        Self {
            role: Role::Assistant,
            content: content.into(),
        }
    }
}

/// What a model does (specs/007-model-choices data-model.md §1 CatalogModel.kind).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelKind {
    /// Translates and explains words (chat models).
    #[default]
    General,
    /// Translates only; never used for explanations (FR-009).
    Translation,
}

impl ModelKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ModelKind::General => "general",
            ModelKind::Translation => "translation",
        }
    }

    pub fn is_general(self) -> bool {
        self == ModelKind::General
    }
}

/// How the model's input is built (specs/007-model-choices data-model.md §1
/// CatalogModel.prompt_format).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PromptFormat {
    /// The model's chat template (002).
    #[default]
    Chat,
    /// `<2{to}> {text}`, run as encoder-decoder (007 research R1).
    LangTag,
}

impl PromptFormat {
    pub fn as_str(self) -> &'static str {
        match self {
            PromptFormat::Chat => "chat",
            PromptFormat::LangTag => "lang_tag",
        }
    }
}

/// The model input of one request (specs/007-model-choices data-model.md §6 GenInput).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GenInput {
    /// Chat messages, rendered with the model's chat template.
    Chat(Vec<ChatMessage>),
    /// One plain input for an encoder-decoder model, e.g. `<2ru> 我在读书。`.
    Seq2Seq(String),
}

/// One generation request (data-model.md §5 GenRequest).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GenRequest {
    pub input: GenInput,
    pub max_tokens: u32,
    /// 0 = greedy.
    pub temperature: f32,
    pub top_p: f32,
    /// GBNF grammar constraining the output (local engine).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grammar: Option<String>,
    /// The same constraint as JSON Schema, for engines that take one (Ollama in 003).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub json_schema: Option<serde_json::Value>,
}

impl GenRequest {
    /// The chat messages; empty for a `Seq2Seq` input.
    pub fn messages(&self) -> &[ChatMessage] {
        match &self.input {
            GenInput::Chat(m) => m,
            GenInput::Seq2Seq(_) => &[],
        }
    }
}

/// Why generation ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GenEnd {
    Stop,
    MaxTokens,
    Cancelled,
}

/// Result of one generation (data-model.md §5 GenOutcome).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GenOutcome {
    pub text: String,
    pub end: GenEnd,
    /// Milliseconds from the start of the request to the first generated text.
    pub ttft_ms: u64,
    /// Generated tokens.
    pub tokens: u32,
}

/// What a loaded engine reports about its model.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ModelInfo {
    /// Installed model id.
    pub id: String,
    pub name: String,
    /// Context length in tokens.
    pub n_ctx: u32,
    pub threads: u32,
    /// How requests to this model are built (007: `lang_tag` for translation-only models).
    #[serde(default, skip_serializing_if = "is_chat")]
    pub prompt_format: PromptFormat,
}

fn is_chat(f: &PromptFormat) -> bool {
    *f == PromptFormat::Chat
}

/// A loaded language model. Implemented by `offlinegloss-llama` (`LlamaEngine`) and by the
/// test `ScriptedEngine`; feature 003 adds a remote engine. Calls are synchronous: the
/// caller runs them on a worker thread and cancels through `cancel`.
pub trait LlmEngine: Send + Sync {
    fn model_info(&self) -> &ModelInfo;

    /// Tokens `text` takes for this model. The default is an estimate (one token per Han
    /// character, about four characters per token otherwise), used for chunking.
    fn count_tokens(&self, text: &str) -> usize {
        estimate_tokens(text)
    }

    /// Generates a reply to `req`, passing text to `on_text` as it is produced. Must stop
    /// within one token (or one prompt batch) after `cancel` is set, returning
    /// `GenEnd::Cancelled` with the text produced so far.
    fn generate(
        &self,
        req: &GenRequest,
        cancel: &CancelFlag,
        on_text: &mut dyn FnMut(&str),
    ) -> Result<GenOutcome, LlmError>;
}

/// Testing hook (research R13): path of a JSON script for the scripted engine. Only
/// honoured in builds with the `test-util` feature (tests, the CLI's `dev-fixtures`).
pub const ENV_TEST_ENGINE: &str = "OFFLINEGLOSS_TEST_ENGINE";

/// The scripted engine named by [`ENV_TEST_ENGINE`], if set and supported by this build.
#[allow(unused_variables)]
pub fn test_engine_from_env(
    model_id: &str,
    prompt_format: PromptFormat,
    n_ctx: u32,
    progress: &mut dyn FnMut(f32),
    cancel: &CancelFlag,
) -> Option<Result<Box<dyn LlmEngine>, LlmError>> {
    #[cfg(feature = "test-util")]
    if let Some(path) = std::env::var_os(ENV_TEST_ENGINE) {
        use crate::test_util::llm::ScriptedEngine;
        let engine = ScriptedEngine::script_from_file(std::path::Path::new(&path))
            .and_then(|s| ScriptedEngine::load(s, model_id, n_ctx, progress, cancel));
        return Some(
            engine.map(|e| Box::new(e.with_prompt_format(prompt_format)) as Box<dyn LlmEngine>),
        );
    }
    None
}

/// Rough token count without a tokenizer (see [`LlmEngine::count_tokens`]).
pub fn estimate_tokens(text: &str) -> usize {
    let (mut han, mut other) = (0usize, 0usize);
    for c in text.chars() {
        if crate::lang::is_han(c) {
            han += 1;
        } else {
            other += 1;
        }
    }
    han + other.div_ceil(4)
}

/// Errors of the LLM layer (data-model.md §5 LlmError). `code()` gives the CLI's JSON
/// error codes (contracts/cli.md "Exit codes").
#[derive(Debug, thiserror::Error)]
pub enum LlmError {
    /// No usable model: none installed, none active, or a build without local support.
    #[error("{0}")]
    ModelNeeded(String),
    #[error(
        "not enough memory to load the model: needs about {}, {} available{}",
        fmt_bytes(*need),
        fmt_bytes(*available),
        hint.as_deref().map(|h| format!(". {h}")).unwrap_or_default()
    )]
    InsufficientMemory {
        need: u64,
        available: u64,
        hint: Option<String>,
    },
    #[error("cannot load model: {0}")]
    ModelLoad(String),
    #[error("cancelled")]
    Cancelled,
    #[error("the model's answer could not be read")]
    InvalidOutput { raw: String },
    #[error("inference failed: {0}")]
    Engine(String),
    /// A request that does not fit the model's context; it is refused, never shortened
    /// (specs/010-long-texts FR-026).
    #[error("the text is too long for the model's context ({tokens} of {n_ctx} tokens)")]
    ContextFull { tokens: usize, n_ctx: u32 },
    /// The answer stopped at the end of the model's context (010 FR-026).
    #[error("the model's answer was cut off by the end of its context")]
    AnswerCut,
    /// The generation engine (Ollama) cannot be reached or lacks the model (003).
    #[error("{0}")]
    EngineUnavailable(String),
    /// The server is older than this client and lacks what a request needs (010 FR-025).
    /// Its code is `engine_unavailable`; the CLI shows it as a note, not as a failure.
    #[error("{0}")]
    ServerTooOld(String),
    /// The generation engine (Ollama) has not enough memory for the model (003). Ollama
    /// gives no sizes, so this is its message, not [`LlmError::InsufficientMemory`].
    #[error("{0}")]
    EngineMemory(String),
    /// An error reported by an OfflineGloss server (003), with its stable code.
    #[error("{0}")]
    Api(crate::api::ApiError),
    #[error(transparent)]
    Core(#[from] CoreError),
}

impl LlmError {
    pub fn code(&self) -> &'static str {
        match self {
            LlmError::ModelNeeded(_) => "model_needed",
            LlmError::InsufficientMemory { .. } | LlmError::EngineMemory(_) => "memory",
            LlmError::ModelLoad(_)
            | LlmError::InvalidOutput { .. }
            | LlmError::Engine(_)
            | LlmError::AnswerCut => "data",
            LlmError::ContextFull { .. } => "invalid_input",
            LlmError::Cancelled => "cancelled",
            LlmError::EngineUnavailable(_) | LlmError::ServerTooOld(_) => "engine_unavailable",
            LlmError::Api(e) => e.code.as_str(),
            LlmError::Core(e) => e.code(),
        }
    }
}

/// `1.2 GB` style (decimal units, as the catalog shows sizes).
pub fn fmt_bytes(n: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut v = n as f64;
    let mut u = 0;
    while v >= 1000.0 && u < UNITS.len() - 1 {
        v /= 1000.0;
        u += 1;
    }
    if u == 0 {
        format!("{n} B")
    } else {
        format!("{v:.1} {}", UNITS[u])
    }
}

/// Removes a `<think>…</think>` block (R7): everything up to the closing tag, or an
/// unterminated opening block entirely.
pub fn strip_think(text: &str) -> &str {
    if let Some(end) = text.find("</think>") {
        return text[end + "</think>".len()..].trim_start();
    }
    match text.find("<think>") {
        Some(start) => text[..start].trim_end(),
        None => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_codes() {
        assert_eq!(LlmError::ModelNeeded("x".into()).code(), "model_needed");
        let e = LlmError::InsufficientMemory {
            need: 5_100_000_000,
            available: 1_000_000_000,
            hint: Some("Try a smaller model".into()),
        };
        assert_eq!(e.code(), "memory");
        assert_eq!(
            e.to_string(),
            "not enough memory to load the model: needs about 5.1 GB, 1.0 GB available. \
             Try a smaller model"
        );
        assert_eq!(LlmError::Cancelled.code(), "cancelled");
        assert_eq!(LlmError::from(CoreError::Cancelled).code(), "cancelled");
        assert_eq!(LlmError::ModelLoad("x".into()).code(), "data");
    }

    #[test]
    fn think_blocks_are_removed() {
        assert_eq!(strip_think("<think>\n\n</think>\n\nПривет"), "Привет");
        assert_eq!(strip_think("Hi <think>hmm"), "Hi");
        assert_eq!(strip_think("plain"), "plain");
    }

    #[test]
    fn token_estimate() {
        assert_eq!(estimate_tokens("图书馆"), 3);
        assert_eq!(estimate_tokens("abcdefgh"), 2);
        assert_eq!(estimate_tokens(""), 0);
    }
}
