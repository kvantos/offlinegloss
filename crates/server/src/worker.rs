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
use offlinegloss_core::llm::LlmError;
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
}

/// The result of a finished job.
#[derive(Debug, Clone)]
pub enum JobOutput {
    Translate(TranslateResult),
    Explain(Box<ExplainResult>),
    Analyze(Box<(Analysis, ModelRun)>),
    Wordings(Box<WordingsResult>),
}

impl JobOutput {
    /// The model that produced it (for the request log).
    pub fn model(&self) -> &str {
        match self {
            JobOutput::Translate(t) => &t.model,
            JobOutput::Explain(e) => &e.explanation.model_id,
            JobOutput::Analyze(a) => &a.1.id,
            JobOutput::Wordings(w) => &w.model,
        }
    }

    /// The response body.
    pub fn to_json(&self) -> String {
        match self {
            JobOutput::Translate(t) => serde_json::to_string(t),
            JobOutput::Explain(e) => serde_json::to_string(e),
            JobOutput::Wordings(w) => serde_json::to_string(w),
            JobOutput::Analyze(_) => unreachable!("ops::WriteCheck makes the response"),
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
        let permit =
            match tokio::time::timeout(s.config.queue_wait, s.permit.clone().acquire_owned()).await
            {
                Ok(Ok(p)) => p,
                Ok(Err(_closed)) => return Err(shutting_down_error()),
                Err(_elapsed) => return Err(busy_error()),
            };
        if s.shutting_down.load(Ordering::SeqCst) {
            return Err(shutting_down_error());
        }
        let cancel = CancelFlag::new();
        let (tx, rx) = mpsc::unbounded_channel();
        let job = Job {
            request,
            cancel: cancel.clone(),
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
        Ok(JobHandle {
            rx,
            guard: CancelGuard(cancel),
        })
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
