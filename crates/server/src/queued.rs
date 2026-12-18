//! A language model that is asked through the worker, one job per request
//! (specs/010-long-texts research R8).
//!
//! The server's writing check runs `analyze` on a blocking thread with a [`QueuedEngine`]:
//! each `generate` submits one [`JobRequest::Generate`] and waits for it, so other requests
//! take turns with a long check instead of waiting for all of it. Setting the cancel flag
//! drops the job's handle, which cancels the running request.

use std::time::Duration;

use offlinegloss_core::api::{ApiError, ErrorCode, StreamEvent};
use offlinegloss_core::cancel::CancelFlag;
use offlinegloss_core::llm::{GenEnd, GenOutcome, GenRequest, LlmEngine, LlmError, ModelInfo};

use crate::worker::{JobMessage, JobOutput, JobRequest, Worker};

/// How often a waiting request looks at its cancel flag.
const CANCEL_POLL: Duration = Duration::from_millis(25);

/// See the module documentation.
pub struct QueuedEngine {
    worker: Worker,
    info: ModelInfo,
    runtime: tokio::runtime::Handle,
}

impl QueuedEngine {
    /// For the model a `WriteModel` job loaded. `runtime` runs the waiting; `generate` must
    /// be called outside it (on a blocking thread).
    pub fn new(worker: Worker, info: ModelInfo, runtime: tokio::runtime::Handle) -> Self {
        Self {
            worker,
            info,
            runtime,
        }
    }
}

/// An error of the worker as the engine's.
fn llm_error(e: ApiError) -> LlmError {
    match e.code {
        ErrorCode::Cancelled => LlmError::Cancelled,
        _ => LlmError::Api(e),
    }
}

impl LlmEngine for QueuedEngine {
    fn model_info(&self) -> &ModelInfo {
        &self.info
    }

    fn generate(
        &self,
        req: &GenRequest,
        cancel: &CancelFlag,
        on_text: &mut dyn FnMut(&str),
    ) -> Result<GenOutcome, LlmError> {
        let cancelled = || GenOutcome {
            text: String::new(),
            end: GenEnd::Cancelled,
            ttft_ms: 0,
            tokens: 0,
        };
        let job = JobRequest::Generate {
            model_id: self.info.id.clone(),
            request: req.clone(),
        };
        self.runtime.block_on(async {
            // One timer for the whole wait: a sleep made anew in each loop would never end
            // while text keeps coming.
            let mut poll = tokio::time::interval(CANCEL_POLL);
            let submit = self.worker.submit(job);
            tokio::pin!(submit);
            let mut handle = loop {
                tokio::select! {
                    h = &mut submit => break h.map_err(llm_error)?,
                    _ = poll.tick() => {
                        if cancel.is_cancelled() {
                            return Ok(cancelled());
                        }
                    }
                }
            };
            loop {
                tokio::select! {
                    m = handle.next() => match m {
                        Some(JobMessage::Event(StreamEvent::Delta(d))) => on_text(&d.text),
                        Some(JobMessage::Event(_)) => {}
                        Some(JobMessage::Done(Ok(JobOutput::Generate(o)))) => return Ok(*o),
                        Some(JobMessage::Done(Ok(_))) => {
                            unreachable!("a generate job answers with a generation")
                        }
                        Some(JobMessage::Done(Err(e))) => return Err(llm_error(e)),
                        None => {
                            return Err(LlmError::Api(crate::worker::shutting_down_error()));
                        }
                    },
                    _ = poll.tick() => {
                        if cancel.is_cancelled() {
                            // Dropping the handle stops the running request.
                            drop(handle);
                            return Ok(cancelled());
                        }
                    }
                }
            }
        })
    }
}
