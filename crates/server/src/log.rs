//! The request log (specs/003-home-server research R14): one line per request with time,
//! operation, status, duration and model. Never the query, text, word or result (FR-007).

use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Writes one line to stderr. A closed stderr (`serve 2>&1 | head`) loses the line but
/// never stops a request or the server, unlike `eprintln!`, which panics.
pub fn stderr_line(args: std::fmt::Arguments<'_>) {
    use std::io::Write;
    let mut err = std::io::stderr().lock();
    let _ = writeln!(err, "{args}").and_then(|()| err.flush());
}

/// Where log lines go.
#[derive(Clone, Default)]
pub enum RequestLog {
    /// stderr (`serve`).
    #[default]
    Stderr,
    /// Nowhere (`serve --quiet`).
    Quiet,
    /// Kept in memory (tests).
    Capture(Arc<Mutex<Vec<String>>>),
}

impl RequestLog {
    pub fn line(&self, op: &str, status: u16, ms: u128, model: Option<&str>) {
        let mut line = format!("{} {op} {status} {ms}ms", now());
        if let Some(m) = model {
            line.push(' ');
            line.push_str(m);
        }
        match self {
            RequestLog::Stderr => stderr_line(format_args!("{line}")),
            RequestLog::Quiet => {}
            RequestLog::Capture(lines) => {
                lines.lock().unwrap_or_else(|e| e.into_inner()).push(line)
            }
        }
    }
}

/// `2026-12-15T10:02:11Z`.
fn now() -> String {
    let t = offlinegloss_core::userdata::db::now_rfc3339();
    match t.split_once('.') {
        Some((secs, _)) => format!("{secs}Z"),
        None => t,
    }
}

/// The operation a path belongs to, for the log.
pub fn operation(path: &str) -> &'static str {
    match path {
        "/v1/health" => "health",
        "/v1/info" => "info",
        "/v1/dict/lookup" => "lookup",
        "/v1/dict/suggest" => "suggest",
        "/v1/translate" => "translate",
        "/v1/explain" => "explain",
        "/v1/write/check" => "write_check",
        "/v1/write/wordings" => "write_wordings",
        "/v1/write/sections" => "write_sections",
        "/v1/text/structure" => "text_structure",
        "/v1/text/repair" => "text_repair",
        "/v1/text/breaks" => "text_breaks",
        "/v1/phrase" | "/v1/phrase/functions" => "phrase",
        p if p == "/mcp" || p.starts_with("/mcp/") => "mcp",
        _ => "unknown",
    }
}

/// A request being served; logged once by [`LogEntry::finish`], or as `499` (client gone)
/// when dropped unfinished.
pub struct LogEntry {
    log: RequestLog,
    op: &'static str,
    started: Instant,
    done: bool,
}

impl LogEntry {
    pub fn new(log: RequestLog, op: &'static str, started: Instant) -> Self {
        Self {
            log,
            op,
            started,
            done: false,
        }
    }

    pub fn finish(&mut self, status: u16, model: Option<&str>) {
        if !self.done {
            self.done = true;
            self.log
                .line(self.op, status, self.started.elapsed().as_millis(), model);
        }
    }
}

impl Drop for LogEntry {
    fn drop(&mut self) {
        self.finish(499, None);
    }
}

/// Marks a response that its handler or body logs itself (generations).
#[derive(Clone, Copy)]
pub struct LoggedByBody;

/// Operation and start time of a request, put into its extensions by the log middleware.
#[derive(Clone, Copy)]
pub struct RequestStart {
    pub op: &'static str,
    pub started: Instant,
}
