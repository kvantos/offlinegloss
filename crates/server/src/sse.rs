//! Server-Sent Events for streamed translate and explain (specs/003-home-server research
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

use crate::log::LogEntry;
use crate::worker::{JobHandle, JobMessage};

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
                Event::default()
                    .event("done")
                    .data(out.to_json().to_string())
            }
            Some(JobMessage::Done(Err(e))) => {
                st.done = true;
                st.log.finish(e.code.http_status(), None);
                Event::default()
                    .event("error")
                    .data(serde_json::to_string(&e).expect("errors serialize"))
            }
            None => return None,
        };
        Some((Ok::<_, Infallible>(event), st))
    });
    Sse::new(events)
        .keep_alive(KeepAlive::new().interval(KEEP_ALIVE))
        .into_response()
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
