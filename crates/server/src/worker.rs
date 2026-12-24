//! The generation worker (specs/003-home-server research R3; data-model.md §4): one OS
//! thread owns the backend and runs one generation at a time. Callers wait for the one
//! permit at most `queue_wait`, then get `busy`. The permit travels with the job and is
//! released when the worker finishes it, so a client that leaves cannot start a second
//! generation beside one still stopping. Every job carries a cancel flag that its handle
//! sets when dropped (the client went away); a job cancelled before it starts is skipped.
//!
//! Between jobs the worker calls [`Backend::unload_if_idle`] every `poll` interval, so an
//! idle model is released after `model.idle_unload_secs` (002 behavior).
//!
//! The server's HTTP handlers and `offlinegloss mcp` share this worker.
//!
//! A writing check asks the model request by request, one [`JobRequest::Generate`] each
//! (specs/010-long-texts research R8), so other requests take turns with it: the permit goes
//! to waiters in arrival order. A check's requests wait without the `busy` limit, and others
//! get `busy` only when a job that is not a check request holds the permit too long.

use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc as std_mpsc;
use std::time::{Duration, Instant};

use offlinegloss_core::api::{
    ApiError, BackendInfo, ErrorCode, ExplainApiRequest, ExplainResult, StreamEvent,
    TranslateApiRequest, TranslateResult, WordingsRequest, WordingsResult, api_error,
};
use offlinegloss_core::backend::Backend;
use offlinegloss_core::cancel::CancelFlag;
use offlinegloss_core::llm::{GenOutcome, GenRequest, LlmError, ModelInfo};
use offlinegloss_core::phrase::{PhraseModelResult, PhraseQuery};
use offlinegloss_core::write::{Analysis, CheckRequest, ModelRun};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc};

/// Seconds a client is told to wait after `busy` (research R3).
pub const RETRY_AFTER_SECS: u32 = 5;

/// Jobs the worker's queue holds (data-model.md §4).
const QUEUE_LEN: usize = 16;

/// How a [`Worker`] waits.
#[derive(Debug, Clone, Copy)]
pub struct WorkerConfig {
    /// How long a request waits for the model before `busy` (`server.queue_wait_secs`).
    pub queue_wait: Duration,
    /// How often an idle worker checks whether to release the model.
    pub poll: Duration,
}

impl Default for WorkerConfig {
    fn default() -> Self {
        Self {
            queue_wait: Duration::from_secs(10),
            poll: Duration::from_secs(1),
        }
    }
}

/// A generation request.
#[derive(Debug, Clone)]
pub enum JobRequest {
    Translate(TranslateApiRequest),
    Explain(ExplainApiRequest),
    /// The model part of a writing check: one job, also when it asks the model several
    /// times (specs/008-writing-assistant research R8).
    Analyze(CheckRequest),
    Wordings(WordingsRequest),
    /// The model part of a phrase search (specs/009-phrase-finder R7).
    Phrase(PhraseQuery),
    /// Choose and load the model of a writing check that runs request by request.
    WriteModel {
        model: Option<String>,
    },
    /// One request of such a check, with the model of its `WriteModel` job.
    Generate {
        model_id: String,
        request: GenRequest,
    },
}

impl JobRequest {
    /// A request of a running writing check: it waits without the `busy` limit, and others
    /// keep waiting while it holds the permit.
    fn is_check_request(&self) -> bool {
        matches!(self, JobRequest::Generate { .. })
    }
}

/// The result of a finished job.
#[derive(Debug, Clone)]
pub enum JobOutput {
    Translate(TranslateResult),
    Explain(Box<ExplainResult>),
    Analyze(Box<(Analysis, ModelRun)>),
    Wordings(Box<WordingsResult>),
    Phrase(Box<PhraseModelResult>),
    WriteModel(Box<(ModelInfo, ModelRun)>),
    Generate(Box<GenOutcome>),
}

impl JobOutput {
    /// The model that produced it (for the request log).
    pub fn model(&self) -> &str {
        match self {
            JobOutput::Translate(t) => &t.model,
            JobOutput::Explain(e) => &e.explanation.model_id,
            JobOutput::Analyze(a) => &a.1.id,
            JobOutput::Wordings(w) => &w.model,
            JobOutput::Phrase(p) => &p.model.id,
            JobOutput::WriteModel(m) => &m.1.id,
            JobOutput::Generate(_) => "",
        }
    }

    /// The response body.
    pub fn to_json(&self) -> String {
        match self {
            JobOutput::Translate(t) => serde_json::to_string(t),
            JobOutput::Explain(e) => serde_json::to_string(e),
            JobOutput::Wordings(w) => serde_json::to_string(w),
            JobOutput::Analyze(_)
            | JobOutput::WriteModel(_)
            | JobOutput::Generate(_)
            | JobOutput::Phrase(_) => {
                unreachable!("ops::WriteCheck and ops::PhraseSearch make the response")
            }
        }
        .expect("results serialize")
    }
}

/// What a job sends back: events, then exactly one `Done`.
#[derive(Debug, Clone)]
pub enum JobMessage {
    Event(StreamEvent),
    Done(Result<JobOutput, ApiError>),
}

struct Job {
    request: JobRequest,
    cancel: CancelFlag,
    tx: mpsc::UnboundedSender<JobMessage>,
    /// Released when the worker is done with the job.
    _permit: OwnedSemaphorePermit,
}

struct Shared {
    backend: Arc<dyn Backend>,
    permit: Arc<Semaphore>,
    jobs: std_mpsc::SyncSender<Job>,
    config: WorkerConfig,
    shutting_down: AtomicBool,
    /// The cancel flag of the running job, for shutdown.
    running: std::sync::Mutex<Option<CancelFlag>>,
    /// Cancelled by [`Worker::shutdown`]; ends open MCP sessions.
    stopping: tokio_util::sync::CancellationToken,
    /// Whether the permit is held by a request of a writing check.
    check_holds: AtomicBool,
}

/// See the module documentation. Cheap to clone.
#[derive(Clone)]
pub struct Worker {
    shared: Arc<Shared>,
}

/// The error of a request made while the server stops (FR-009).
pub fn shutting_down_error() -> ApiError {
    ApiError::new(
        ErrorCode::EngineUnavailable,
        "the server is shutting down; try again when it is back",
    )
}

/// The `busy` error with its retry time.
pub fn busy_error() -> ApiError {
    ApiError {
        retry_after: Some(RETRY_AFTER_SECS),
        ..ApiError::new(
            ErrorCode::Busy,
            format!(
                "the model is busy with another request; try again in {RETRY_AFTER_SECS} \
                 seconds"
            ),
        )
    }
}

impl Worker {
    /// Starts the worker thread with `backend`.
    pub fn start(backend: Arc<dyn Backend>, config: WorkerConfig) -> Self {
        let (tx, rx) = std_mpsc::sync_channel::<Job>(QUEUE_LEN);
        let shared = Arc::new(Shared {
            backend,
            permit: Arc::new(Semaphore::new(1)),
            jobs: tx,
            config,
            shutting_down: AtomicBool::new(false),
            running: std::sync::Mutex::new(None),
            stopping: tokio_util::sync::CancellationToken::new(),
            check_holds: AtomicBool::new(false),
        });
        let weak = Arc::downgrade(&shared);
        std::thread::Builder::new()
            .name("generation".into())
            .spawn(move || run_worker(rx, weak))
            .expect("spawn the generation thread");
        Self { shared }
    }

    /// Cancelled when the worker shuts down: long-lived connections (MCP sessions) end
    /// with it instead of holding the server open for its whole grace period.
    pub fn stopping(&self) -> tokio_util::sync::CancellationToken {
        self.shared.stopping.clone()
    }

    pub fn backend(&self) -> &Arc<dyn Backend> {
        &self.shared.backend
    }

    pub fn config(&self) -> WorkerConfig {
        self.shared.config
    }

    /// The backend's info, read on a blocking thread (it never waits for the permit).
    pub async fn info(&self) -> Result<BackendInfo, ApiError> {
        let backend = self.shared.backend.clone();
        match tokio::task::spawn_blocking(move || backend.info()).await {
            Ok(r) => r.map_err(|e| api_error(&e)),
            Err(_) => Err(ApiError::new(ErrorCode::Internal, "info failed")),
        }
    }

    /// Waits for the permit (at most `queue_wait`, else `busy`) and queues the job. The
    /// returned handle receives its messages; dropping it cancels the job.
    pub async fn submit(&self, request: JobRequest) -> Result<JobHandle, ApiError> {
        let s = &self.shared;
        if s.shutting_down.load(Ordering::SeqCst) {
            return Err(shutting_down_error());
        }
        let check = request.is_check_request();
        let acquire = s.permit.clone().acquire_owned();
        tokio::pin!(acquire);
        let permit = loop {
            if check {
                break acquire.as_mut().await;
            }
            match tokio::time::timeout(s.config.queue_wait, acquire.as_mut()).await {
                Ok(p) => break p,
                // A check request is next or running: wait on, the line moves (R8).
                Err(_elapsed) if s.check_holds.load(Ordering::SeqCst) => continue,
                Err(_elapsed) => return Err(busy_error()),
            }
        };
        let Ok(permit) = permit else {
            return Err(shutting_down_error());
        };
        s.check_holds.store(check, Ordering::SeqCst);
        if s.shutting_down.load(Ordering::SeqCst) {
            return Err(shutting_down_error());
        }
        // Before the job is sent: when the caller leaves while it is handed over, this future
        // is dropped, and the guard with it cancels the job.
        let guard = CancelGuard(CancelFlag::new());
        let (tx, rx) = mpsc::unbounded_channel();
        let job = Job {
            request,
            cancel: guard.0.clone(),
            tx,
            _permit: permit,
        };
        // The permit limits the queue to one job, so this never blocks for long.
        let jobs = s.jobs.clone();
        let sent = tokio::task::spawn_blocking(move || jobs.send(job).is_ok())
            .await
            .unwrap_or(false);
        if !sent {
            return Err(shutting_down_error());
        }
        Ok(JobHandle { rx, guard })
    }

    /// Stops taking jobs, cancels the running one (its caller gets the shutdown error) and
    /// lets the worker thread end (FR-009).
    pub fn shutdown(&self) {
        let s = &self.shared;
        s.shutting_down.store(true, Ordering::SeqCst);
        s.permit.close();
        s.stopping.cancel();
        if let Some(c) = s.running.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            c.cancel();
        }
    }
}

/// Sets the cancel flag when dropped.
struct CancelGuard(CancelFlag);

impl Drop for CancelGuard {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

/// A queued or running job. Dropping it cancels the job (research R3 drop guard).
pub struct JobHandle {
    rx: mpsc::UnboundedReceiver<JobMessage>,
    guard: CancelGuard,
}

impl JobHandle {
    /// The next message; `None` after `Done`.
    pub async fn next(&mut self) -> Option<JobMessage> {
        self.rx.recv().await
    }

    /// Waits for the result, passing events to `on_event`.
    pub async fn finish(
        mut self,
        mut on_event: impl FnMut(StreamEvent),
    ) -> Result<JobOutput, ApiError> {
        while let Some(m) = self.next().await {
            match m {
                JobMessage::Event(e) => on_event(e),
                JobMessage::Done(r) => return r,
            }
        }
        // The worker ended without answering: it stopped for shutdown.
        Err(shutting_down_error())
    }

    /// The job's cancel flag.
    pub fn cancel_flag(&self) -> &CancelFlag {
        &self.guard.0
    }
}

fn run_worker(rx: std_mpsc::Receiver<Job>, shared: std::sync::Weak<Shared>) {
    loop {
        let poll = match shared.upgrade() {
            Some(s) if !s.shutting_down.load(Ordering::SeqCst) => s.config.poll,
            _ => return,
        };
        match rx.recv_timeout(poll) {
            Ok(job) => {
                let Some(s) = shared.upgrade() else { return };
                run_job(&s, job);
            }
            Err(std_mpsc::RecvTimeoutError::Timeout) => {
                let Some(s) = shared.upgrade() else { return };
                s.backend.unload_if_idle(Instant::now());
            }
            Err(std_mpsc::RecvTimeoutError::Disconnected) => return,
        }
    }
}

fn run_job(s: &Shared, job: Job) {
    let Job {
        request,
        cancel,
        tx,
        _permit,
    } = job;
    // The client left while the job waited: never start it.
    if cancel.is_cancelled() {
        return;
    }
    *s.running.lock().unwrap_or_else(|e| e.into_inner()) = Some(cancel.clone());
    let mut on_event = |e: StreamEvent| {
        let _ = tx.send(JobMessage::Event(e));
    };
    let backend = s.backend.as_ref();
    let result = std::panic::catch_unwind(AssertUnwindSafe(|| match &request {
        JobRequest::Translate(r) => backend
            .translate(r, &cancel, &mut on_event)
            .map(JobOutput::Translate),
        JobRequest::Explain(r) => backend
            .explain(r, &cancel, &mut on_event)
            .map(|e| JobOutput::Explain(Box::new(e))),
        JobRequest::Analyze(r) => backend
            .write_analyze(r, &cancel, &mut on_event)
            .map(|a| JobOutput::Analyze(Box::new(a))),
        JobRequest::Wordings(r) => backend
            .write_wordings(r, &cancel, &mut on_event)
            .map(|w| JobOutput::Wordings(Box::new(w))),
        JobRequest::Phrase(q) => backend
            .phrase_model(q, &cancel, &mut on_event)
            .map(|p| JobOutput::Phrase(Box::new(p))),
        JobRequest::WriteModel { model } => backend
            .write_model(model.as_deref(), &cancel, &mut on_event)
            .map(|m| JobOutput::WriteModel(Box::new(m))),
        JobRequest::Generate { model_id, request } => backend
            .write_generate(model_id, request, &cancel, &mut |t| {
                on_event(StreamEvent::Delta(offlinegloss_core::api::DeltaEvent {
                    text: t.to_owned(),
                }))
            })
            .map(|o| JobOutput::Generate(Box::new(o))),
    }));
    *s.running.lock().unwrap_or_else(|e| e.into_inner()) = None;
    let result = match result {
        Ok(Ok(out)) => Ok(out),
        Ok(Err(e)) => Err(job_error(s, &e)),
        Err(_panic) => Err(ApiError::new(
            ErrorCode::Internal,
            "the generation failed unexpectedly",
        )),
    };
    let _ = tx.send(JobMessage::Done(result));
}

fn job_error(s: &Shared, e: &LlmError) -> ApiError {
    let err = api_error(e);
    if err.code == ErrorCode::Cancelled && s.shutting_down.load(Ordering::SeqCst) {
        shutting_down_error()
    } else {
        err
    }
}
