//! The machine's own models as a [`Backend`] (specs/003-home-server research R2): model
//! choice by roles and language rules (007), the memory check (002 FR-008), lazy load
//! through an [`EngineLoader`], one loaded model at a time with reload when the chosen
//! model changes, and idle unload. Moved here from the CLI so the CLI, the server and
//! `offlinegloss mcp` behave the same (FR-003).

use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use super::{Backend, EngineLoader, LoadSpec};
use crate::api::{
    BackendInfo, DictionaryEvent, EngineInfo, ExplainApiRequest, ExplainResult, LoadState,
    MetaEvent, ModelRole, Operation, StatusEvent, StreamEvent, TranslateApiRequest,
    TranslateResult, WordingsRequest, WordingsResult,
};
use crate::cancel::CancelFlag;
use crate::dict::ogdict::KeyKind;
use crate::dict::registry::{self as dictionaries, OpenDict};
use crate::lang::Lang;
use crate::llm::catalog::ModelCatalog;
use crate::llm::explain::{self, ExplainRequest};
use crate::llm::memory::{self, Fit};
use crate::llm::registry::{self, InstalledModel, ModelChoice};
use crate::llm::translate::{self, TranslateRequest};
use crate::llm::{
    GenOutcome, GenRequest, LlmEngine, LlmError, ModelInfo, PromptFormat, fmt_bytes, service,
};
use crate::normalize::normalize_key;
use crate::paths::Paths;
use crate::phrase::{self, PhraseModelResult, PhraseQuery};
use crate::settings::Settings;
use crate::sysmem::{self, DeviceClass};
use crate::userdata::db::UserDb;
use crate::write::analyze::{self, Analysis};
use crate::write::{CheckRequest, ModelRun, wording};
use crate::{CoreError, Result};

/// A memory situation the owner may want to show or decide on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemoryNotice<'a> {
    /// Memory is tight (002 `Fit::Warn`); return `false` to cancel the load.
    Tight {
        model: &'a str,
        need: u64,
        available: u64,
    },
    /// The model does not fit but `force_load` is set; it is loaded anyway.
    Forced {
        model: &'a str,
        need: u64,
        available: u64,
    },
}

/// The words of the installed dictionaries, for the repair of split words
/// (specs/011-text-structure R3).
pub struct KnownWords(Vec<OpenDict>);

impl KnownWords {
    /// `None` without an enabled dictionary; the repair works without one.
    pub fn open(paths: &Paths) -> Result<Option<Self>> {
        let db = UserDb::open(&paths.user_db())?;
        let dicts = dictionaries::open_enabled(&db, paths, &[])?;
        Ok((!dicts.is_empty()).then_some(Self(dicts)))
    }

    /// Whether one of them has `word`, also as a form of another word.
    pub fn has(&self, word: &str) -> bool {
        let key = normalize_key(word);
        let kinds = [KeyKind::Headword, KeyKind::Variant, KeyKind::Form];
        self.0
            .iter()
            .any(|d| d.dict.find(&key, &kinds).is_ok_and(|hits| !hits.is_empty()))
    }
}

/// How a [`LocalBackend`] loads models.
pub struct LocalOptions {
    /// CPU threads (`--threads`); default `model.threads` or the physical cores.
    pub threads: Option<u32>,
    /// Load even when the memory check refuses (`--force-load`).
    pub force_load: bool,
    /// Called for [`MemoryNotice`]s; `false` cancels the load. Default: go ahead.
    pub on_memory: Box<dyn Fn(MemoryNotice<'_>) -> bool + Send + Sync>,
}

impl Default for LocalOptions {
    fn default() -> Self {
        Self {
            threads: None,
            force_load: false,
            on_memory: Box::new(|_| true),
        }
    }
}

struct Loaded {
    id: String,
    engine: Box<dyn LlmEngine>,
    last_used: Instant,
}

/// See the module documentation.
pub struct LocalBackend {
    paths: Paths,
    settings: Settings,
    catalog: ModelCatalog,
    loader: Box<dyn EngineLoader>,
    options: LocalOptions,
    loaded: Mutex<Option<Loaded>>,
}

impl LocalBackend {
    /// `catalog` is the model catalog last fetched (for memory estimates, model languages
    /// and smaller-model hints); an empty one works.
    pub fn new(
        paths: Paths,
        settings: Settings,
        catalog: ModelCatalog,
        loader: Box<dyn EngineLoader>,
        options: LocalOptions,
    ) -> Self {
        Self {
            paths,
            settings,
            catalog,
            loader,
            options,
            loaded: Mutex::new(None),
        }
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn paths(&self) -> &Paths {
        &self.paths
    }

    fn db(&self) -> Result<UserDb> {
        UserDb::open(&self.paths.user_db())
    }

    fn state(&self) -> MutexGuard<'_, Option<Loaded>> {
        // A panic while holding the lock leaves at worst a stale engine; keep going.
        self.loaded.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The id of the loaded model, if any.
    pub fn loaded_model(&self) -> Option<String> {
        self.state().as_ref().map(|l| l.id.clone())
    }

    /// Releases the loaded model; `true` if one was loaded (`translate -i` `:unload`).
    pub fn unload(&self) -> bool {
        self.state().take().is_some()
    }

    /// The model for a translation from `from` to `to` (007 data-model.md §3).
    pub fn choose_translate(
        &self,
        explicit: Option<&str>,
        from: Option<Lang>,
        to: Option<Lang>,
    ) -> std::result::Result<ModelChoice, LlmError> {
        registry::choose_translate(
            &self.db()?,
            &self.paths,
            &self.settings,
            &self.catalog,
            explicit,
            from,
            to,
        )
    }

    /// The general model for an explanation (007 data-model.md §3).
    pub fn choose_explain(
        &self,
        explicit: Option<&str>,
        word_lang: Option<Lang>,
    ) -> std::result::Result<ModelChoice, LlmError> {
        registry::choose_explain(
            &self.db()?,
            &self.paths,
            &self.settings,
            explicit,
            word_lang,
        )
    }

    pub fn context_len(&self, model: &InstalledModel) -> u32 {
        context_len(&self.settings, model)
    }

    /// 002 FR-008: estimate, compare with available memory, warn or refuse.
    fn memory_check(
        &self,
        model: &InstalledModel,
        n_ctx: u32,
    ) -> std::result::Result<(), LlmError> {
        let need = memory::estimate(model, Some(&self.catalog), n_ctx);
        let available = sysmem::available_memory();
        match memory::check(need, available) {
            Fit::Ok => Ok(()),
            Fit::Warn => {
                let go = (self.options.on_memory)(MemoryNotice::Tight {
                    model: &model.id,
                    need,
                    available,
                });
                if go {
                    Ok(())
                } else {
                    Err(CoreError::Cancelled.into())
                }
            }
            Fit::Refuse if self.options.force_load => {
                (self.options.on_memory)(MemoryNotice::Forced {
                    model: &model.id,
                    need,
                    available,
                });
                Ok(())
            }
            Fit::Refuse => Err(LlmError::InsufficientMemory {
                need,
                available,
                hint: Some(smaller_model_hint(&self.catalog, model, available)),
            }),
        }
    }

    /// Loads `model` into a new engine, not kept by the backend (`eval`): memory check,
    /// `status` events with progress, cancellable.
    pub fn load_engine(
        &self,
        model: &InstalledModel,
        cancel: &CancelFlag,
        on_event: &mut dyn FnMut(StreamEvent),
    ) -> std::result::Result<Box<dyn LlmEngine>, LlmError> {
        let n_ctx = self.context_len(model);
        self.memory_check(model, n_ctx)?;
        let threads = sysmem::threads(self.options.threads.unwrap_or(self.settings.model.threads));
        let spec = LoadSpec {
            path: model.file_path(&self.paths),
            model_id: model.id.clone(),
            name: model.name.clone(),
            n_ctx,
            threads,
            prompt_format: model.meta.prompt_format,
        };
        let status = |state, progress| {
            StreamEvent::Status(StatusEvent {
                state,
                model: model.id.clone(),
                progress,
            })
        };
        on_event(status(LoadState::Loading, Some(0.0)));
        let engine = self.loader.load(
            &spec,
            &mut |p| on_event(status(LoadState::Loading, Some(p))),
            cancel,
        )?;
        on_event(status(LoadState::Loaded, None));
        Ok(engine)
    }

    /// The engine for `model` in `slot`: the loaded one if it is that model, else the old
    /// one is freed first (one model at a time, 002 FR-019) and `model` is loaded.
    fn ensure_loaded<'a>(
        &self,
        slot: &'a mut Option<Loaded>,
        model: &InstalledModel,
        cancel: &CancelFlag,
        on_event: &mut dyn FnMut(StreamEvent),
    ) -> std::result::Result<&'a mut Loaded, LlmError> {
        if slot.as_ref().is_some_and(|l| l.id != model.id) {
            *slot = None;
        }
        if slot.is_none() {
            let engine = self.load_engine(model, cancel, on_event)?;
            *slot = Some(Loaded {
                id: model.id.clone(),
                engine,
                last_used: Instant::now(),
            });
        }
        Ok(slot.as_mut().expect("loaded above"))
    }

    fn meta(choice: &ModelChoice, detected_from: Option<Lang>) -> StreamEvent {
        StreamEvent::Meta(MetaEvent {
            model: choice.model.id.clone(),
            model_reason: choice.reason.as_str().to_owned(),
            notes: choice.notes.clone(),
            detected_from,
        })
    }
}

/// Context length: 1024 for `lang_tag` models (007 research R1), else config
/// `model.context`, else the device class default.
pub fn context_len(settings: &Settings, model: &InstalledModel) -> u32 {
    if model.meta.prompt_format == PromptFormat::LangTag {
        return translate::SEQ2SEQ_CONTEXT;
    }
    match settings.model.context {
        0 => DeviceClass::current().default_context(),
        n => n,
    }
}

fn smaller_model_hint(catalog: &ModelCatalog, model: &InstalledModel, available: u64) -> String {
    let fits = catalog
        .models
        .iter()
        .filter(|m| m.id != model.id && memory::check(m.mem_required, available) == Fit::Ok)
        .min_by_key(|m| m.mem_required);
    match fits {
        Some(m) => format!(
            "Close other programs, or use a smaller model such as '{}' ({}); \
             `--force-load` loads anyway",
            m.id,
            fmt_bytes(m.mem_required)
        ),
        None => "Close other programs or use a smaller model; `--force-load` loads anyway".into(),
    }
}

impl Backend for LocalBackend {
    fn info(&self) -> std::result::Result<BackendInfo, LlmError> {
        let db = self.db()?;
        let models = registry::list(&db)?
            .into_iter()
            .filter_map(|m| {
                let roles = registry::roles(&m, &self.settings);
                (!roles.is_empty()).then(|| ModelRole {
                    id: m.id.clone(),
                    name: m.name.clone(),
                    kind: m.meta.kind.as_str().to_owned(),
                    roles,
                })
            })
            .collect();
        let dictionaries = super::dictionary_infos(&self.paths)?;
        Ok(BackendInfo {
            engine: EngineInfo {
                kind: "local".into(),
                url: None,
            },
            models,
            languages: Lang::ALL.to_vec(),
            dictionaries,
            operations: Operation::ALL.to_vec(),
            features: crate::api::FEATURES.map(str::to_owned).to_vec(),
        })
    }

    fn translate(
        &self,
        req: &TranslateApiRequest,
        cancel: &CancelFlag,
        on_event: &mut dyn FnMut(StreamEvent),
    ) -> std::result::Result<TranslateResult, LlmError> {
        translate::validate_text(&req.text)?;
        let (source, detected) = translate::source_lang(&req.text, req.from)?;
        let to = translate::target_lang(req.to, source, self.settings.translate.target)?;
        let choice = self.choose_translate(req.model.as_deref(), Some(source), Some(to))?;
        on_event(Self::meta(&choice, detected.then_some(source)));

        let mut slot = self.state();
        let loaded = self.ensure_loaded(&mut slot, &choice.model, cancel, on_event)?;
        let started = Instant::now();
        let core_req = TranslateRequest {
            text: req.text.clone(),
            from: req.from,
            to,
        };
        let max_part = DeviceClass::current().max_part_tokens();
        let result = service::translate(
            loaded.engine.as_ref(),
            &core_req,
            max_part,
            cancel,
            &mut |c| {
                on_event(StreamEvent::Delta(crate::api::DeltaEvent {
                    text: c.to_owned(),
                }))
            },
        );
        loaded.last_used = Instant::now();
        let t = result?;
        if t.cancelled {
            return Err(LlmError::Cancelled);
        }
        Ok(TranslateResult {
            text: t.text,
            from: t.from,
            to: t.to,
            detected: t.detected,
            model: t.model_id,
            model_reason: choice.reason.as_str().to_owned(),
            notes: choice.notes,
            parts: t.parts,
            ms: started.elapsed().as_millis() as u64,
        })
    }

    fn explain(
        &self,
        req: &ExplainApiRequest,
        cancel: &CancelFlag,
        on_event: &mut dyn FnMut(StreamEvent),
    ) -> std::result::Result<ExplainResult, LlmError> {
        let (word, context) = explain::validate(&req.word, req.context.as_deref())?;
        let hits = super::explain_dictionary(&self.paths, &word, req.from)?;
        on_event(StreamEvent::Dictionary(DictionaryEvent {
            entries: hits.clone(),
        }));
        let word_lang = explain::word_lang(&word, req.from, &hits)?;
        let choice = self.choose_explain(req.model.as_deref(), Some(word_lang))?;
        on_event(Self::meta(&choice, req.from.is_none().then_some(word_lang)));

        let mut slot = self.state();
        let loaded = self.ensure_loaded(&mut slot, &choice.model, cancel, on_event)?;
        let core_req = ExplainRequest {
            word,
            context,
            lang: req.lang.unwrap_or(self.settings.explain.lang),
            from: req.from,
        };
        let result = service::explain(loaded.engine.as_ref(), &core_req, &hits, cancel);
        loaded.last_used = Instant::now();
        Ok(ExplainResult {
            explanation: result?,
            model_reason: choice.reason.as_str().to_owned(),
            notes: choice.notes,
        })
    }

    /// Uses the model for explanations of English words (FR-022).
    fn write_analyze(
        &self,
        req: &CheckRequest,
        cancel: &CancelFlag,
        on_event: &mut dyn FnMut(StreamEvent),
    ) -> std::result::Result<(Analysis, ModelRun), LlmError> {
        // Before a model is loaded for nothing.
        crate::write::validate_text(&req.text)?;
        analyze::validate_request(req)?;
        let choice = registry::choose_write(
            &self.db()?,
            &self.paths,
            &self.settings,
            req.model.as_deref(),
        )?;
        on_event(Self::meta(&choice, None));

        let mut slot = self.state();
        let loaded = self.ensure_loaded(&mut slot, &choice.model, cancel, on_event)?;
        let started = Instant::now();
        let result = analyze::analyze(
            loaded.engine.as_ref(),
            req,
            &self.settings.write,
            cancel,
            &mut |step| on_event(super::findings_event(step)),
        );
        loaded.last_used = Instant::now();
        let run = ModelRun {
            id: choice.model.id.clone(),
            reason: choice.reason.as_str().to_owned(),
            notes: choice.notes,
            ms: started.elapsed().as_millis() as u64,
            error: None,
        };
        Ok((result?, run))
    }

    fn checks_in_steps(&self) -> bool {
        true
    }

    fn write_model(
        &self,
        model: Option<&str>,
        cancel: &CancelFlag,
        on_event: &mut dyn FnMut(StreamEvent),
    ) -> std::result::Result<(ModelInfo, ModelRun), LlmError> {
        let choice = registry::choose_write(&self.db()?, &self.paths, &self.settings, model)?;
        on_event(Self::meta(&choice, None));
        let mut slot = self.state();
        let loaded = self.ensure_loaded(&mut slot, &choice.model, cancel, on_event)?;
        let info = loaded.engine.model_info().clone();
        let run = ModelRun {
            id: choice.model.id.clone(),
            reason: choice.reason.as_str().to_owned(),
            notes: choice.notes,
            ms: 0,
            error: None,
        };
        Ok((info, run))
    }

    fn write_generate(
        &self,
        model_id: &str,
        req: &GenRequest,
        cancel: &CancelFlag,
        on_text: &mut dyn FnMut(&str),
    ) -> std::result::Result<GenOutcome, LlmError> {
        let choice =
            registry::choose_write(&self.db()?, &self.paths, &self.settings, Some(model_id))?;
        let mut slot = self.state();
        let loaded = self.ensure_loaded(&mut slot, &choice.model, cancel, &mut |_| {})?;
        let out = loaded.engine.generate(req, cancel, on_text);
        loaded.last_used = Instant::now();
        out
    }

    fn write_wordings(
        &self,
        req: &WordingsRequest,
        cancel: &CancelFlag,
        on_event: &mut dyn FnMut(StreamEvent),
    ) -> std::result::Result<WordingsResult, LlmError> {
        // Before a model is loaded for nothing.
        let place = wording::place_in(
            &req.text,
            req.format.unwrap_or_default(),
            req.start,
            req.end,
        )?;
        if let Some(p) = &req.problem {
            wording::validate_problem(p)?;
        }
        let choice = registry::choose_write(
            &self.db()?,
            &self.paths,
            &self.settings,
            req.model.as_deref(),
        )?;
        on_event(Self::meta(&choice, None));

        let mut slot = self.state();
        let loaded = self.ensure_loaded(&mut slot, &choice.model, cancel, on_event)?;
        let started = Instant::now();
        let result = wording::wordings(
            loaded.engine.as_ref(),
            &req.text,
            &place,
            req.problem.as_deref(),
            req.needs_fact,
            req.audience.unwrap_or(self.settings.write.audience),
            cancel,
        );
        loaded.last_used = Instant::now();
        Ok(WordingsResult {
            place,
            suggestions: result?.suggestions,
            model: choice.model.id.clone(),
            model_reason: choice.reason.as_str().to_owned(),
            notes: choice.notes,
            ms: started.elapsed().as_millis() as u64,
        })
    }

    fn phrase_model(
        &self,
        req: &PhraseQuery,
        cancel: &CancelFlag,
        on_event: &mut dyn FnMut(StreamEvent),
    ) -> std::result::Result<PhraseModelResult, LlmError> {
        // Before a model is loaded for nothing.
        phrase::validate_model_query(req)?;
        let db = self.db()?;
        let choice =
            registry::choose_phrase(&db, &self.paths, &self.settings, req.model.as_deref())?;
        let dicts = phrase::checks::english_dictionaries(&db, &self.paths)?;
        drop(db);
        on_event(Self::meta(&choice, None));

        let mut slot = self.state();
        let loaded = self.ensure_loaded(&mut slot, &choice.model, cancel, on_event)?;
        let started = Instant::now();
        let part = phrase::ask_model(loaded.engine.as_ref(), req, &dicts, cancel);
        loaded.last_used = Instant::now();
        let part = part?;
        Ok(PhraseModelResult {
            groups: part.groups,
            skipped: part.skipped,
            model: ModelRun {
                id: choice.model.id.clone(),
                reason: choice.reason.as_str().to_owned(),
                notes: choice.notes,
                ms: started.elapsed().as_millis() as u64,
                error: None,
            },
        })
    }

    fn unload_if_idle(&self, now: Instant) {
        let limit = match self.settings.model.idle_unload_secs {
            0 => return,
            n => Duration::from_secs(n),
        };
        // A running generation holds the lock: it is not idle.
        let Ok(mut slot) = self.loaded.try_lock() else {
            return;
        };
        if slot
            .as_ref()
            .is_some_and(|l| now.saturating_duration_since(l.last_used) >= limit)
        {
            *slot = None;
        }
    }
}
