//! Lookup, suggest, info, the writing check and the phrase finder as the HTTP API and the MCP tools both answer them
//! (contracts/http-api.md, mcp-tools.md): one place for their checks and results, so the
//! two cannot drift (FR-023).

use offlinegloss_core::api::{
    API_VERSION, ApiError, BreaksRequest, BreaksResult, ErrorCode, FindingsEvent, LookupParams,
    PhraseFunctions, PhrasesEvent, RepairRequest, ServerInfo, StreamEvent, StructureResult,
    SuggestParams, SuggestResult, TextRequest, WordingsRequest, core_api_error,
};
use offlinegloss_core::backend::local::KnownWords;
use offlinegloss_core::dict::{LookupQuery, LookupResult, lookup, registry};
use offlinegloss_core::paths::Paths;
use offlinegloss_core::phrase::{self, PhraseQuery, PhraseResult};
use offlinegloss_core::structure::Languages;
use offlinegloss_core::structure::repair::{Known, Repair, RepairResult};
use offlinegloss_core::userdata::db::UserDb;
use offlinegloss_core::write::{
    self, CheckRequest, CheckResult, ModelError, ModelRun, Part, Speller, WriteSettings, analyze,
    text, wording,
};

use crate::queued::QueuedEngine;
use crate::worker::{JobHandle, JobOutput, JobRequest, Worker};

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

// ------------------------------------------------------------------ any text

/// Runs what needs no model on a blocking thread, so that a long text does not hold up other
/// requests; never waits for the generation worker.
async fn instant<T: Send + 'static>(
    f: impl FnOnce() -> offlinegloss_core::Result<T> + Send + 'static,
) -> Result<T, ApiError> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|_| ApiError::new(ErrorCode::Internal, "reading the text failed"))?
        .map_err(|e| core_api_error(&e))
}

/// `POST /v1/text/structure`, the `text_structure` tool.
pub async fn text_structure(req: TextRequest) -> Result<StructureResult, ApiError> {
    instant(move || text::structure_of(&req.text, req.format.unwrap_or_default())).await
}

/// `POST /v1/text/repair`, the `repair_text` tool: with the installed dictionaries.
pub async fn text_repair(paths: Paths, req: RepairRequest) -> Result<RepairResult, ApiError> {
    instant(move || {
        let words = KnownWords::open(&paths)?;
        let has = words.as_ref().map(|w| |word: &str| w.has(word));
        let known = has.as_ref().map(|h| h as Known<'_>);
        let format = req.format.unwrap_or_default();
        Repair::of(&req.text, format, Languages::builtin(), known)?.result(&req.refuse)
    })
    .await
}

/// `POST /v1/text/breaks`, the `suggest_breaks` tool: with the server's limits.
pub async fn text_breaks(
    settings: WriteSettings,
    req: BreaksRequest,
) -> Result<BreaksResult, ApiError> {
    instant(move || {
        let format = req.format.unwrap_or_default();
        text::breaks_in(&req.text, format, &settings, &req.paragraphs)
    })
    .await
}

// ------------------------------------------------------------------ writing check

/// The sections of a text: `POST /v1/write/sections`, the `list_sections` tool.
pub fn sections(
    req: &write::parts::SectionsRequest,
) -> Result<write::parts::SectionsResult, ApiError> {
    let shape = write::text::Shape {
        email: false,
        format: req.format.unwrap_or_default(),
    };
    write::parts::list(&req.text, shape).map_err(|e| core_api_error(&e))
}

/// A writing check whose rules are done: `POST /v1/write/check`, the `check_text` tool. The
/// rules need neither a model nor the generation permit (specs/008-writing-assistant
/// FR-035).
pub struct WriteCheck {
    req: CheckRequest,
    result: CheckResult,
    settings: WriteSettings,
}

/// Sets a cancel flag when dropped: the client left.
struct CancelOnDrop(offlinegloss_core::cancel::CancelFlag);

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

impl WriteCheck {
    /// Checks the input and runs the rules, if asked for, on a blocking thread.
    pub async fn start(
        paths: Paths,
        settings: WriteSettings,
        mut req: CheckRequest,
    ) -> Result<Self, ApiError> {
        if req.parts.is_empty() {
            return Err(invalid("parts must name \"rules\", \"model\" or both"));
        }
        write::language_of(&req.text, req.format.unwrap_or_default())
            .map_err(|e| core_api_error(&e))?;
        if req.parts.contains(&Part::Model) {
            write::validate_text(&req.text).map_err(|e| core_api_error(&e))?;
            analyze::validate_request(&req).map_err(|e| core_api_error(&e))?;
        }
        tokio::task::spawn_blocking(move || {
            let run_settings = settings.clone();
            let mut result = if req.parts.contains(&Part::Rules) {
                let speller = Speller::open(&UserDb::open(&paths.user_db())?, &paths)?;
                write::check_rules(&req, &settings, &speller)
            } else {
                write::empty_result(&req, &settings)
            }?;
            if !req.parts.contains(&Part::Model) {
                result.without_model(&req);
            }
            // The model may run on a server with other settings (`mcp --server`).
            req.profile = Some(result.profile);
            req.audience = Some(result.audience);
            Ok(Self {
                req,
                result,
                settings: run_settings,
            })
        })
        .await
        .map_err(|_| ApiError::new(ErrorCode::Internal, "the check failed"))?
        .map_err(|e| core_api_error(&e))
    }

    pub fn has(&self, part: Part) -> bool {
        self.req.parts.contains(&part)
    }

    /// Waits for the model and starts its part: loading the model, when the backend asks it
    /// request by request (specs/010-long-texts R8), else the whole part as one job.
    pub async fn submit(&self, worker: &Worker) -> Result<JobHandle, ApiError> {
        let job = if worker.backend().checks_in_steps() {
            JobRequest::WriteModel {
                model: self.req.model.clone(),
            }
        } else {
            JobRequest::Analyze(self.req.clone())
        };
        worker.submit(job).await
    }

    /// The model part, request by request through the worker, with the model of `run`.
    async fn analyze(
        &self,
        worker: &Worker,
        info: offlinegloss_core::llm::ModelInfo,
        mut run: ModelRun,
        on_event: &mut (impl FnMut(StreamEvent) + Send),
    ) -> Result<(write::Analysis, ModelRun), ApiError> {
        let cancel = offlinegloss_core::cancel::CancelFlag::new();
        let _left = CancelOnDrop(cancel.clone());
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<StreamEvent>();
        let engine = QueuedEngine::new(worker.clone(), info, tokio::runtime::Handle::current());
        let (req, settings) = (self.req.clone(), self.settings.clone());
        let task = tokio::task::spawn_blocking(move || {
            let started = std::time::Instant::now();
            let a = analyze::analyze(&engine, &req, &settings, &cancel, &mut |step| {
                let _ = tx.send(offlinegloss_core::backend::findings_event(step));
            });
            (a, started.elapsed())
        });
        tokio::pin!(task);
        let (a, took) = loop {
            tokio::select! {
                Some(e) = rx.recv() => on_event(e),
                r = &mut task => {
                    while let Ok(e) = rx.try_recv() {
                        on_event(e);
                    }
                    break r.map_err(|_| ApiError::new(ErrorCode::Internal, "the check failed"))?;
                }
            }
        };
        run.ms = took.as_millis() as u64;
        let a = a.map_err(|e| match e {
            offlinegloss_core::llm::LlmError::Api(a) => a,
            e => offlinegloss_core::api::api_error(&e),
        })?;
        Ok((a, run))
    }

    /// Sends the rule findings, then runs the model part (`job` when it was submitted
    /// before). When that fails, the rule findings are still the answer (FR-020).
    pub async fn run(
        mut self,
        worker: &Worker,
        job: Option<JobHandle>,
        mut on_event: impl FnMut(StreamEvent) + Send,
    ) -> Result<CheckResult, ApiError> {
        if self.has(Part::Rules) {
            on_event(StreamEvent::Findings(Box::new(FindingsEvent {
                check: "rules".into(),
                findings: self.result.findings.clone(),
                summary: Some(self.result.summary.clone()),
                ..FindingsEvent::default()
            })));
        }
        if !self.has(Part::Model) {
            return Ok(self.result);
        }
        let off = self.result.summary.off.clone();
        let outcome = async {
            let job = match job {
                Some(j) => j,
                None => self.submit(worker).await?,
            };
            let mut forward = |mut e: StreamEvent| {
                if let StreamEvent::Findings(f) = &mut e {
                    let f = f.as_mut();
                    write::leave_out(&off, &mut f.findings, &mut f.main_message, &mut f.tone);
                }
                on_event(e);
            };
            match job.finish(&mut forward).await? {
                JobOutput::WriteModel(m) => {
                    let (info, run) = *m;
                    self.analyze(worker, info, run, &mut forward).await
                }
                JobOutput::Analyze(a) => Ok(*a),
                _ => unreachable!("a check's job answers with its model or its analysis"),
            }
        }
        .await;
        match outcome {
            Ok(a) => {
                let (mut a, run) = a;
                write::leave_out(&off, &mut a.findings, &mut a.main_message, &mut a.tone);
                self.result.add_analysis(a, run);
            }
            Err(e) if self.has(Part::Rules) => {
                self.result.model = Some(ModelRun {
                    id: self.req.model.unwrap_or_default(),
                    reason: String::new(),
                    notes: Vec::new(),
                    ms: 0,
                    error: Some(ModelError {
                        code: e.code.as_str().to_owned(),
                        message: e.message,
                    }),
                });
            }
            Err(e) => return Err(e),
        }
        Ok(self.result)
    }
}

/// Checks the input of `POST /v1/write/wordings` before it waits for the model.
pub fn check_wordings(req: &WordingsRequest) -> Result<(), ApiError> {
    wording::place_in(
        &req.text,
        req.format.unwrap_or_default(),
        req.start,
        req.end,
    )
    .and_then(|_| wording::validate_problem(req.problem.as_deref().unwrap_or_default()))
    .map_err(|e| core_api_error(&e))
}

// ------------------------------------------------------------------ phrase finder

/// `GET /v1/phrase/functions`: the phrase bank, built in; needs no model.
pub fn phrase_functions() -> PhraseFunctions {
    PhraseFunctions {
        functions: phrase::bank::functions(),
    }
}

/// A phrase search whose offline part is done: `POST /v1/phrase`, the `find_phrases` tool.
/// The offline part needs neither a model nor the generation permit (specs/009-phrase-finder
/// FR-020); the model part is one worker job.
pub struct PhraseSearch {
    query: PhraseQuery,
    result: PhraseResult,
}

impl PhraseSearch {
    /// Checks the query and runs the offline part, if asked for, on a blocking thread with
    /// its own database connection.
    pub async fn start(paths: Paths, query: PhraseQuery) -> Result<Self, ApiError> {
        if query.parts.is_empty() {
            return Err(invalid("parts must name \"offline\", \"model\" or both"));
        }
        query.validate().map_err(|e| core_api_error(&e))?;
        if query.has_part(phrase::Part::Model) {
            phrase::validate_model_query(&query).map_err(|e| core_api_error(&e))?;
        }
        tokio::task::spawn_blocking(move || {
            let result = if query.has_part(phrase::Part::Offline) {
                let db = UserDb::open(&paths.user_db())?;
                phrase::search_installed(&query, &db, &paths)?
            } else {
                PhraseResult::empty(&query.query)
            };
            Ok(Self { query, result })
        })
        .await
        .map_err(|_| ApiError::new(ErrorCode::Internal, "the phrase search failed"))?
        .map_err(|e| core_api_error(&e))
    }

    pub fn has(&self, part: phrase::Part) -> bool {
        self.query.has_part(part)
    }

    /// Waits for the model and starts the model part.
    pub async fn submit(&self, worker: &Worker) -> Result<JobHandle, ApiError> {
        worker.submit(JobRequest::Phrase(self.query.clone())).await
    }

    /// Sends the offline groups, then runs the model part (`job` when it was submitted
    /// before). When that fails, the offline results are still the answer (FR-012).
    pub async fn run(
        mut self,
        worker: &Worker,
        job: Option<JobHandle>,
        mut on_event: impl FnMut(StreamEvent) + Send,
    ) -> Result<PhraseResult, ApiError> {
        let offline = self.has(phrase::Part::Offline);
        if offline {
            on_event(StreamEvent::Phrases(Box::new(PhrasesEvent {
                base_form: self.result.base_form.clone(),
                groups: self.result.groups.clone(),
                hidden: self.result.hidden,
                skipped: self.result.skipped.clone(),
            })));
        }
        if !self.has(phrase::Part::Model) {
            return Ok(self.result);
        }
        let outcome = async {
            let job = match job {
                Some(j) => j,
                None => self.submit(worker).await?,
            };
            match job.finish(&mut on_event).await? {
                JobOutput::Phrase(m) => Ok::<_, ApiError>(*m),
                _ => unreachable!("a phrase job answers with phrases"),
            }
        }
        .await;
        match outcome {
            Ok(m) => {
                self.result.groups.extend(m.groups);
                self.result.skipped.extend(m.skipped);
                self.result.model = Some(m.model);
                self.result.sort_groups();
            }
            Err(e) if offline => {
                self.result.model = Some(ModelRun {
                    id: self.query.model.unwrap_or_default(),
                    reason: String::new(),
                    notes: Vec::new(),
                    ms: 0,
                    error: Some(ModelError {
                        code: e.code.as_str().to_owned(),
                        message: e.message,
                    }),
                });
            }
            Err(e) => return Err(e),
        }
        Ok(self.result)
    }
}
