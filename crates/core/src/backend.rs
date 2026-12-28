//! One interface for translate, explain and the writing check, whoever runs them (specs/003-home-server
//! research R2): [`LocalBackend`] runs the machine's own models; the server crate adds an
//! Ollama backend and the remote crate a client of an OfflineGloss server. The CLI, the
//! server's HTTP handlers and the MCP tools all call a [`Backend`]; prompts and output
//! checks stay in [`crate::llm::service`].
//!
//! Synchronous with callbacks, like [`LlmEngine`]: the core has no async runtime.

use std::path::PathBuf;
use std::time::Instant;

use crate::api::DictInfo;
use crate::api::{
    BackendInfo, ExplainApiRequest, ExplainResult, FindingsEvent, StreamEvent, TranslateApiRequest,
    TranslateResult, WordingsRequest, WordingsResult,
};
use crate::cancel::CancelFlag;
use crate::dict::{self, EntryHit, LookupQuery};
use crate::lang::Lang;
use crate::llm::{GenOutcome, GenRequest, LlmEngine, LlmError, ModelInfo, PromptFormat, explain};
use crate::paths::Paths;
use crate::phrase::{PhraseModelResult, PhraseQuery};
use crate::userdata::db::UserDb;
use crate::write::analyze::{Analysis, Step};
use crate::write::{CheckRequest, ModelRun};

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

    /// The model part of a writing check (specs/008-writing-assistant research R8); the rules
    /// never go through a backend. `on_event` gets `meta`, `status` and one `findings` event
    /// per finished request.
    fn write_analyze(
        &self,
        req: &CheckRequest,
        cancel: &CancelFlag,
        on_event: &mut dyn FnMut(StreamEvent),
    ) -> Result<(Analysis, ModelRun), LlmError>;

    /// Other wordings for one place of a text (specs/008-writing-assistant research R7).
    /// `on_event` gets `meta` and `status`.
    fn write_wordings(
        &self,
        req: &WordingsRequest,
        cancel: &CancelFlag,
        on_event: &mut dyn FnMut(StreamEvent),
    ) -> Result<WordingsResult, LlmError>;

    /// The model part of a phrase search (specs/009-phrase-finder research R7): `on_event`
    /// gets `meta` and `status`. The offline part never goes through a backend.
    fn phrase_model(
        &self,
        _req: &PhraseQuery,
        _cancel: &CancelFlag,
        _on_event: &mut dyn FnMut(StreamEvent),
    ) -> Result<PhraseModelResult, LlmError> {
        Err(LlmError::EngineUnavailable(
            "phrase search with the model is not available here".into(),
        ))
    }

    /// Whether [`Backend::write_model`] and [`Backend::write_generate`] work, so that a
    /// server can let other requests in between a check's requests.
    fn checks_in_steps(&self) -> bool {
        false
    }

    /// Chooses and loads the model of a writing check (`model` or the configured one), for
    /// a check that asks it request by request (specs/010-long-texts research R8).
    /// `on_event` gets `meta` and `status`. The [`ModelRun`] has no time yet.
    fn write_model(
        &self,
        _model: Option<&str>,
        _cancel: &CancelFlag,
        _on_event: &mut dyn FnMut(StreamEvent),
    ) -> Result<(ModelInfo, ModelRun), LlmError> {
        Err(LlmError::Engine(
            "this backend runs a writing check in one piece".into(),
        ))
    }

    /// One request of a writing check to the model `model_id` of [`Backend::write_model`];
    /// loads it again when another model was loaded in between.
    fn write_generate(
        &self,
        _model_id: &str,
        _req: &GenRequest,
        _cancel: &CancelFlag,
        _on_text: &mut dyn FnMut(&str),
    ) -> Result<GenOutcome, LlmError> {
        Err(LlmError::Engine(
            "this backend runs a writing check in one piece".into(),
        ))
    }

    /// Releases the model when it has not been used for `model.idle_unload_secs`. The core
    /// has no timer: the owner's loop calls this (the server's worker, `translate -i`).
    fn unload_if_idle(&self, _now: Instant) {}
}

/// The event for one step of the writing check: `findings` for a finished request, `plan`
/// and `progress` for a text read in parts.
pub fn findings_event(step: Step) -> StreamEvent {
    let mut e = FindingsEvent::default();
    let check = match step {
        Step::Plan {
            requests,
            parts,
            checks,
            estimate_secs,
        } => {
            return StreamEvent::Plan(crate::api::PlanEvent {
                requests,
                parts,
                checks: checks.into_iter().map(str::to_owned).collect(),
                estimate_secs,
            });
        }
        Step::Progress {
            done,
            requests,
            check,
            section,
            paragraph,
            remaining_secs,
        } => {
            return StreamEvent::Progress(crate::api::ProgressEvent {
                done,
                requests,
                check: check.into(),
                section,
                paragraph,
                remaining_secs,
            });
        }
        Step::Intent { intent, proposed } => {
            e.intent = Some(intent);
            e.intent_proposed = Some(proposed);
            "intent"
        }
        Step::Parts {
            main_message,
            findings,
        } => {
            e.main_message = main_message;
            e.findings = findings;
            "parts"
        }
        Step::Tone { tone, findings } => {
            e.tone = tone;
            e.findings = findings;
            "tone"
        }
        Step::Overlap { findings } => {
            e.findings = findings;
            "overlap"
        }
        Step::Grammar { findings } => {
            e.findings = findings;
            "grammar"
        }
    };
    check.clone_into(&mut e.check);
    StreamEvent::Findings(Box::new(e))
}

/// The enabled dictionaries, for [`Backend::info`].
pub fn dictionary_infos(paths: &Paths) -> Result<Vec<DictInfo>, LlmError> {
    let db = UserDb::open(&paths.user_db())?;
    Ok(dict::registry::list(&db, paths)?
        .dictionaries
        .into_iter()
        .filter(|d| d.enabled)
        .map(|d| {
            let mut langs = d.meta.source_langs.clone();
            for l in &d.meta.target_langs {
                if !langs.contains(l) {
                    langs.push(l.clone());
                }
            }
            DictInfo {
                id: d.id,
                name: d.meta.name,
                langs,
                license: d.meta.license,
                entries: d.meta.entry_count,
            }
        })
        .collect())
}

/// The dictionary entries an explanation of `word` starts from (002 FR-018): the top hits
/// of the enabled dictionaries, sent as the `dictionary` event and given to the model.
pub fn explain_dictionary(
    paths: &Paths,
    word: &str,
    from: Option<Lang>,
) -> Result<Vec<EntryHit>, LlmError> {
    let db = UserDb::open(&paths.user_db())?;
    let dicts = dict::registry::open_enabled(&db, paths, &[])?;
    let found = dict::lookup::lookup(
        &dicts,
        &LookupQuery {
            lang: from,
            ..LookupQuery::new(word.to_owned())
        },
    )?;
    Ok(explain::dictionary_hits(&found.hits))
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
