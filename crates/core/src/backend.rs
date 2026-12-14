//! One interface for translate and explain, whoever runs them (specs/003-home-server
//! research R2): [`LocalBackend`] runs the machine's own models; the server crate adds an
//! Ollama backend and the remote crate a client of an OfflineGloss server. The CLI, the
//! server's HTTP handlers and the MCP tools all call a [`Backend`]; prompts and output
//! checks stay in [`crate::llm::service`].
//!
//! Synchronous with callbacks, like [`LlmEngine`]: the core has no async runtime.

use std::path::PathBuf;
use std::time::Instant;

use crate::api::{
    BackendInfo, ExplainApiRequest, ExplainResult, StreamEvent, TranslateApiRequest,
    TranslateResult,
};
use crate::cancel::CancelFlag;
use crate::llm::{LlmEngine, LlmError, PromptFormat};

pub mod local;

pub use local::{LocalBackend, LocalOptions, MemoryNotice};

/// Translate and explain behind one interface (data-model.md §3).
pub trait Backend: Send + Sync {
    /// Engine, models with roles, languages, dictionaries and operations.
    fn info(&self) -> Result<BackendInfo, LlmError>;

    /// Translates `req`; `on_event` gets `meta`, `status` (while a model loads) and `delta`
    /// events in that order. Cancellation returns [`LlmError::Cancelled`] (the text so far
    /// has been passed to `on_event`).
    fn translate(
        &self,
        req: &TranslateApiRequest,
        cancel: &CancelFlag,
        on_event: &mut dyn FnMut(StreamEvent),
    ) -> Result<TranslateResult, LlmError>;

    /// Explains a word; `on_event` gets `dictionary`, `meta` and `status` events.
    fn explain(
        &self,
        req: &ExplainApiRequest,
        cancel: &CancelFlag,
        on_event: &mut dyn FnMut(StreamEvent),
    ) -> Result<ExplainResult, LlmError>;

    /// Releases the model when it has not been used for `model.idle_unload_secs`. The core
    /// has no timer: the owner's loop calls this (the server's worker, `translate -i`).
    fn unload_if_idle(&self, _now: Instant) {}
}

/// What to load: a model file and how to run it.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadSpec {
    pub path: PathBuf,
    pub model_id: String,
    pub name: String,
    /// Context length in tokens.
    pub n_ctx: u32,
    pub threads: u32,
    pub prompt_format: PromptFormat,
}

/// Loads model files into engines: llama.cpp (`offlinegloss-llama`) or the scripted test
/// engine. Must report progress (0–1) and stop when `cancel` is set.
pub trait EngineLoader: Send + Sync {
    fn load(
        &self,
        spec: &LoadSpec,
        progress: &mut dyn FnMut(f32),
        cancel: &CancelFlag,
    ) -> Result<Box<dyn LlmEngine>, LlmError>;
}

/// The loader of a program: the scripted engine when [`crate::llm::ENV_TEST_ENGINE`] is set
/// (builds with `test-util` only), else `inner`, else "no local model support".
pub struct DefaultLoader {
    inner: Option<Box<dyn EngineLoader>>,
}

impl DefaultLoader {
    pub fn new(inner: Option<Box<dyn EngineLoader>>) -> Self {
        Self { inner }
    }
}

impl EngineLoader for DefaultLoader {
    fn load(
        &self,
        spec: &LoadSpec,
        progress: &mut dyn FnMut(f32),
        cancel: &CancelFlag,
    ) -> Result<Box<dyn LlmEngine>, LlmError> {
        if let Some(engine) = crate::llm::test_engine_from_env(
            &spec.model_id,
            spec.prompt_format,
            spec.n_ctx,
            progress,
            cancel,
        ) {
            return engine;
        }
        match &self.inner {
            Some(l) => l.load(spec, progress, cancel),
            None => Err(LlmError::ModelNeeded(
                "this build of offlinegloss has no local model support (built without the \
                 `local` feature)"
                    .into(),
            )),
        }
    }
}
