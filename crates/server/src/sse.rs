//! Server-Sent Events for streamed answers (specs/003-home-server research
//! R4): the job's events, then `done` with the full result or `error` with the error
//! object. The stream owns the job's handle, so when the client goes away and the server
//! drops the stream, the job is cancelled (research R3 drop guard). Keep-alive comments
//! every half second make a closed connection show up within a second even while nothing
//! else is written (model loading, explanations).

use std::convert::Infallible;
use std::time::Duration;

use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use futures_util::stream;
use offlinegloss_core::api::{ApiError, StreamEvent};
use offlinegloss_core::phrase::PhraseResult;
use offlinegloss_core::write::CheckResult;
use tokio::sync::mpsc;

use crate::log::LogEntry;
use crate::ops::{PhraseSearch, WriteCheck};
use crate::worker::{JobHandle, JobMessage, Worker};

/// How often an idle stream writes a comment line.
const KEEP_ALIVE: Duration = Duration::from_millis(500);

struct State {
    handle: JobHandle,
    log: LogEntry,
    done: bool,
}

/// The event stream of `handle`; the request is logged when the stream ends (or `499` when
/// the client left first).
pub fn response(handle: JobHandle, log: LogEntry) -> Response {
    let state = State {
        handle,
        log,
        done: false,
    };
    let events = stream::unfold(state, |mut st| async move {
        if st.done {
            return None;
        }
        let event = match st.handle.next().await {
            Some(JobMessage::Event(e)) => Event::default().event(e.name()).data(e.data()),
            Some(JobMessage::Done(Ok(out))) => {
                st.done = true;
                st.log.finish(200, Some(out.model()));
                Event::default().event("done").data(out.to_json())
            }
            Some(JobMessage::Done(Err(e))) => {
                st.done = true;
                st.log.finish(e.code.http_status(), None);
                error_event(&e)
            }
            None => return None,
        };
        Some((Ok::<_, Infallible>(event), st))
    });
    stream_response(events)
}

fn stream_response(
    events: impl stream::Stream<Item = Result<Event, Infallible>> + Send + 'static,
) -> Response {
    Sse::new(events)
        .keep_alive(KeepAlive::new().interval(KEEP_ALIVE))
        .into_response()
}

fn error_event(e: &ApiError) -> Event {
    Event::default()
        .event("error")
        .data(serde_json::to_string(e).expect("errors serialize"))
}

/// The event stream of a writing check: the rule findings at once, before the model is
/// waited for.
pub fn write_check(
    check: WriteCheck,
    worker: Worker,
    job: Option<JobHandle>,
    log: LogEntry,
) -> Response {
    task(
        move |send| async move { check.run(&worker, job, send).await },
        log,
        model_of,
    )
}

/// The event stream of a phrase search: the offline groups at once, before the model is
/// waited for (specs/009-phrase-finder contracts/http-api.md).
pub fn phrase(
    search: PhraseSearch,
    worker: Worker,
    job: Option<JobHandle>,
    log: LogEntry,
) -> Response {
    task(
        move |send| async move { search.run(&worker, job, send).await },
        log,
        phrase_model_of,
    )
}

/// Streams the events `run` sends, then `done` with its result or `error`. `run` works on
/// a task of its own that ends, and with it the model's job, when the client goes away.
fn task<R, F, Fut>(run: F, mut log: LogEntry, model: fn(&R) -> Option<&str>) -> Response
where
    R: serde::Serialize + Send + 'static,
    F: FnOnce(Box<dyn FnMut(StreamEvent) + Send>) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = Result<R, ApiError>> + Send,
{
    let (tx, rx) = mpsc::unbounded_channel::<Event>();
    tokio::spawn(async move {
        let events = tx.clone();
        let run = run(Box::new(move |e: StreamEvent| {
            let _ = events.send(Event::default().event(e.name()).data(e.data()));
        }));
        let result = tokio::select! {
            r = run => r,
            // Dropping the log entry unfinished logs 499.
            () = tx.closed() => return,
        };
        let last = match &result {
            Ok(r) => {
                log.finish(200, model(r));
                Event::default()
                    .event("done")
                    .data(serde_json::to_string(r).expect("results serialize"))
            }
            Err(e) => {
                log.finish(e.code.http_status(), None);
                error_event(e)
            }
        };
        let _ = tx.send(last);
    });
    stream_response(stream::unfold(rx, |mut rx| async move {
        rx.recv().await.map(|e| (Ok(e), rx))
    }))
}

/// The model that answered, for the request log.
pub fn model_of(r: &CheckResult) -> Option<&str> {
    let m = r.model.as_ref().filter(|m| m.error.is_none())?;
    Some(m.id.as_str())
}

/// The model that answered a phrase search, for the request log.
pub fn phrase_model_of(r: &PhraseResult) -> Option<&str> {
    let m = r.model.as_ref().filter(|m| m.error.is_none())?;
    Some(m.id.as_str())
}

/// `true` when the client asked for an event stream with its `Accept` header.
pub fn accepts_event_stream(headers: &axum::http::HeaderMap) -> bool {
    headers
        .get_all(axum::http::header::ACCEPT)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .any(|v| {
            v.split(';')
                .next()
                .is_some_and(|m| m.trim().eq_ignore_ascii_case("text/event-stream"))
        })
}
