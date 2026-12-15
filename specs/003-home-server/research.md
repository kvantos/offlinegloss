# Research: Home Server — HTTP API and MCP

Decisions for [plan.md](plan.md). Each: decision, rationale, alternatives.

## R1. Crate layout

**Decision**: add `crates/server` (`offlinegloss-server`): the axum app, the generation worker,
the Ollama engine and the MCP adapter (stdio and HTTP). The remote client (`RemoteBackend`, SSE
reader) goes into `crates/remote`. Wire types and the `Backend` interface go into core
(`core::api`, `core::backend`). The CLI gains `serve`, `mcp` and `server check|token`, and
`--server`/`--token`/`--local` on `translate` and `explain`.

**Rationale**: the constitution already names `server` as a workspace crate and puts wire types
in core, so server and client cannot drift. `offlinegloss mcp` must work in builds without local
inference (FR-030); the server crate therefore builds without `llama` and gets local inference
through a feature that the CLI turns on with its own `local` feature.

**Alternatives considered**: a separate `mcp` crate (one more crate for ~300 lines; the HTTP MCP
endpoint lives in the server anyway); MCP inside the CLI crate (the server would need it too).

## R2. One `Backend` for CLI, server and MCP

**Decision**: core defines

```rust
pub trait Backend: Send + Sync {
    fn info(&self) -> Result<BackendInfo, LlmError>;
    fn translate(&self, req: &TranslateRequest, cancel: &CancelFlag,
                 on_event: &mut dyn FnMut(StreamEvent)) -> Result<TranslateResult, LlmError>;
    fn explain(&self, req: &ExplainRequest, cancel: &CancelFlag,
               on_event: &mut dyn FnMut(StreamEvent)) -> Result<ExplainResult, LlmError>;
    /// Release the model when it has been idle for `model.idle_unload_secs`; called by the
    /// owner's loop (the core has no timer). Default: nothing to release.
    fn unload_if_idle(&self, _now: Instant) {}
}
```

`LocalBackend` (core) holds what `cli/src/engine.rs` does today: model choice by roles and
language rules (007), the memory check, lazy load through an `EngineLoader` (implemented by
`crates/llama` and by `ScriptedEngine`), one loaded model at a time with reload when the chosen
model changes, idle unload (`unload_if_idle`, driven by the caller: the interactive
`translate -i` loop and the server's worker), and the calls to `service::translate` /
`service::explain`. `OllamaBackend` (server, R9) implements `Backend` directly: Ollama models
are names, not installed files, so model roles, language rules and the memory check do not
apply. `RemoteBackend` (remote) sends the same requests to a server. The CLI, the server's HTTP
handlers and the MCP tools all call a `Backend`; dictionary lookup stays a direct core call (it
never needs a backend).

**Rationale**: constitution II names a `Backend` trait in core and puts prompts in one place.
Today model choice and loading live in the CLI; the server and `offlinegloss mcp` need exactly
the same behavior (FR-003, FR-023), so it moves to core once. Synchronous with callbacks like
`LlmEngine`, so the CLI stays synchronous and the core gets no async runtime.

**Alternatives considered**: a remote `LlmEngine` that sends raw generation requests to the
server (prompts would run on the client: breaks "black box" and FR-017 notes); an async trait
(pulls tokio into core and the sync CLI); Ollama through `LocalBackend` with a pluggable model
chooser (makes the Phase 2 refactor carry Ollama cases it does not need; the registry,
memory check and context selection would all need "not for Ollama" branches).

## R3. Async server over a synchronous engine

**Decision**: the server owns one generation worker: an OS thread that owns the backend
(`LocalBackend` or `OllamaBackend`). The worker waits for the next job with a timeout of
`model.idle_unload_secs` and calls `unload_if_idle` when the wait ends without a job. Handlers send a job (request, `CancelFlag`, event sender) over a bounded tokio
channel and read events from a tokio mpsc. A permit (`tokio::sync::Semaphore` with 1 permit)
is acquired with a timeout of `server.queue_wait_secs` (default 10 s); on timeout the handler
answers `busy` with `Retry-After: 5`. Each job carries a drop guard: when the HTTP response or
SSE stream is dropped (client gone), the guard sets the job's `CancelFlag`; a job whose flag is
set before it starts is skipped. Dictionary lookup and suggest run on `spawn_blocking` with
their own read-only database connection and never take the permit. `offlinegloss mcp` (stdio)
uses the same worker, so tool calls that an AI host sends at the same time are run one by one
with the same queue wait and `busy` answer.

**Rationale**: llama.cpp generation is CPU-bound and one model fits in memory at a time; one
worker is the semaphore of architecture.md §4. Cancellation within one token already exists
(`CancelFlag`, 002), so FR-006 / SC-005 need only the drop guard.

**Alternatives considered**: `spawn_blocking` per request with a shared mutex around the
engine (waiting requests hold blocking threads; harder to time out); more than one generation
at a time for Ollama (Ollama queues itself; one slot keeps behavior the same — a later setting).

## R4. Wire format and streaming

**Decision**: JSON bodies; field names follow the CLI's existing `--json` output (002, 007) so
one shape serves CLI scripts, apps and MCP. Streaming by Server-Sent Events when the request has
`"stream": true` or `Accept: text/event-stream`. Events:

| Event | Data | When |
|---|---|---|
| `dictionary` | `{"entries":[…]}` | explain: first, before any model is chosen |
| `meta` | `{"model":…, "model_reason":…, "notes":[…], "detected_from":…}` | once, when the model is chosen |
| `status` | `{"state":"loading","model":…,"progress":0.4}`, then `{"state":"loaded",…}` | only when the model must be loaded |
| `delta` | `{"text":…}` | translation pieces |
| `done` | the full non-streaming response | last event on success |
| `error` | `{"code":…, "message":…}` | last event on failure |

Order: `dictionary` (explain), `meta`, `status`… (when a model loads), `delta`… (translate),
then `done` or `error`. `meta` comes before `status` because the model is chosen before it is
loaded, so a client can say which model is loading (implementation of T005; the CLI prints the
notes, then the load progress, then the header). Servers may send only the first `loading`
and the `loaded` status event instead of every progress step.

Explanations are not streamed token by token (002 parses them as a whole); a streamed explain
sends `dictionary`, `meta`, `status`…, then `done`.

**Rationale**: SSE is plain HTTP that browsers, curl and simple clients read; constitution IV
makes non-streaming first-class. Reusing CLI JSON avoids a third format.

**Alternatives considered**: WebSockets (bidirectional is not needed; harder for simple
clients); NDJSON streaming (fine for programs, but browsers and many HTTP tools handle SSE
natively).

## R5. Errors

**Decision**: `{"error":{"code","message"}}` with these codes and HTTP statuses:

| Code | HTTP | Meaning |
|---|---|---|
| `invalid_input` | 400 | bad language, text too long, empty word, bad JSON, POST without `Content-Type: application/json` |
| `unauthorized` | 401 | missing or wrong token |
| `forbidden` | 403 | request from a web page: an `Origin` header, or a non-local `Host` with `--no-auth` (R6) |
| `not_found` | 404 | unknown path or unknown dictionary/model id in a request |
| `payload_too_large` | 413 | body over 256 KiB |
| `model_needed` | 503 | no usable model (+ hint) |
| `engine_unavailable` | 503 | Ollama unreachable or its model missing |
| `memory` | 503 | the model does not fit in available memory now |
| `busy` | 503 | queue wait exceeded; `Retry-After` header |
| `cancelled` | 499 in logs only | client went away (never seen by that client) |
| `internal` | 500 | anything else, message without request text |

The CLI maps them to its exit codes (002): `model_needed`/`engine_unavailable` → 6, `memory` →
7, `unauthorized`/`forbidden`/`invalid_input`/`payload_too_large` → 2, `not_found` → 1,
`busy`/unreachable → 6 with the retry hint, `internal` → 4.

The body limit is 256 KiB, not 64 KiB: 10,000 characters (the text limit) can take 60 KB or
more when a client escapes non-ASCII text as `\uXXXX` (Python's default), and the text limit,
not the body limit, is the rule users meet (`invalid_input` with the character count).

## R6. Access token

**Decision**: 32 random bytes from the OS (`getrandom`), base64url without padding, stored in
`<data_dir>/server/token` with mode 0600 (created on first `serve`). `offlinegloss server token`
prints it; `--new` replaces it (running servers read it at start, so they need a restart; the
command says so). Comparison in constant time (a 10-line function; no new crate).
`Authorization: Bearer <token>` on everything except `GET /v1/health`. `serve --no-auth` is
refused unless every listen address is loopback.

**Browser protection**: a web page in a browser can send requests to `127.0.0.1` and, through
DNS rebinding, even read the answers. Browsers always send an `Origin` header on such requests;
native clients (CLI, GUI, Android, Blossom, curl) do not. So the server answers `403 forbidden`
to every request that has an `Origin` header (also on `/mcp`, as the MCP 2026-07-28 revision
requires), and with `--no-auth` also to every request whose `Host` is not `127.0.0.1`,
`localhost` or `[::1]` (with any port). POST bodies must be `application/json` (a browser
cannot send that without a preflight that the server does not answer). The server sends no
CORS headers. An allowlist of web origins can be added later when a web client exists.

**Rationale**: constitution IV; a file with 0600 keeps the secret out of `config.toml`, which
users share or put in dotfile repositories; the browser rules close the one gap a token
does not cover (`--no-auth` on loopback) at the cost of one small middleware.

**Alternatives considered**: token in `config.toml` (easy to leak); per-client tokens (accounts
are out of scope).

## R7. Listening address and port

**Decision**: default `127.0.0.1:7737`; `serve --listen <addr:port>` (repeatable) or setting
`server.listen`. To serve the home network: `--listen 0.0.0.0:7737`. The address(es) are printed
at startup as given; for `0.0.0.0` the line adds "use this machine's network address from
other devices" (listing the machine's LAN addresses would need another dependency).

**Rationale**: spec FR-002 (local by default). 7737 is not assigned by IANA and not used by
common local tools (Ollama 11434, llama-server 8080).

## R8. MCP (spike S1 first)

**Decision**: use the official Rust SDK `rmcp` (3.x, `server`, `macros`, `transport-io`,
`transport-streamable-http-server` features): stdio for `offlinegloss mcp`, its streamable HTTP
service mounted at `/mcp` on the server behind the token middleware. Tools: `lookup`, `suggest`,
`translate`, `explain`, `info`; each returns structured content (the HTTP JSON) plus a short
text rendering; errors are tool results with `isError` and the stable code (FR-023). Progress
notifications during long generations where the host asks for them; cancellation from the host
sets the `CancelFlag`.

**Spike S1** (before any MCP code; recorded here): with the pinned `rmcp` version,
(a) which MCP revisions it speaks — the current revision is 2026-07-28 (stateless HTTP,
required `MCP-Protocol-Version`, `Mcp-Method`/`Mcp-Name` headers, Origin check), and hosts may
still use 2025-11-25; (b) Claude Code and GitHub Copilot (VS Code agent mode) list and call the
tools over stdio and over HTTP with a bearer token header; (c) the HTTP service mounts in our
axum version behind a middleware; (d) host cancellation reaches the tool.

**Spike S1 result (2026-12-14): GO** with `rmcp = "=3.14.0"`, `default-features = false`,
features `base64`, `macros`, `server`, `transport-io`, `transport-streamable-http-server`
(no chrono, no TLS, no OpenSSL in the tree). Checked with a scratch server (one dictionary-like
tool and one slow tool) driven by a JSON-RPC script and curl:

- (a) Revisions: it speaks 2024-11-05 … 2025-11-25 (with `initialize`; over HTTP with
  `Mcp-Session-Id` sessions) and 2026-07-28 (stateless; needs the `MCP-Protocol-Version`,
  `Mcp-Method`, `Mcp-Name` headers and the request `_meta` fields — answered with JSON-RPC
  `-32602` when missing). Hosts on either revision work.
- (b) stdio: `initialize`, `tools/list` (schemas from `schemars` with doc comments as field
  descriptions), `tools/call` with `structuredContent` + text, exit on EOF. Missing arguments
  give an `isError` result naming the field (`missing field \`q\``), as FR-023 asks.
- (c) HTTP: `StreamableHttpService` mounts with `Router::route_service("/mcp", …)` in axum
  0.8 behind a `from_fn` bearer middleware (401 without the token). Its own `Host` check is
  loopback-only by default, so the server calls `disable_allowed_hosts()` and applies its own
  rules (R6); `enforce_origin_validation()` answers 403 to any `Origin`, matching R6.
- (d) Cancellation: `notifications/cancelled` over stdio cancels `RequestContext::ct` within
  0.1 s; over HTTP, a client that disconnects cancels it too. The tool maps `ct` to a
  `CancelFlag`.
- Server name and version must be set in `get_info` (the default is `rmcp`).
- `rmcp` needs Rust 1.88: the workspace MSRV moves from 1.85 to 1.88.
- Not yet checked: real hosts (Claude Code, GitHub Copilot in VS Code). They are part of the
  manual check T046; the protocol behavior they depend on is covered above.

**Fallback** (not needed) if S1 had failed: a hand-written JSON-RPC MCP server for stdio (initialize,
tools/list, tools/call, cancellation; about 300 lines) and HTTP MCP deferred to a follow-up.

**Rationale**: one SDK maintained by the MCP project tracks spec revisions, which change fast;
our tool surface is small, so a fallback stays cheap.

## R9. Ollama engine

**Decision**: `OllamaBackend` (in `crates/server`) implements `Backend` directly (R2): it uses
`server.ollama_translate_model` (else `server.ollama_model`) for translate and
`server.ollama_model` for explain; a request's `model` must name one of the two, else
`not_found`; notes and `model_reason` (`"ollama"`) are filled as locally. It calls core's
`service::translate` / `service::explain` with an `OllamaEngine`, which implements `LlmEngine`
with `POST /api/chat`: `stream: true`,
`think: false`, `options: {temperature, top_p, num_predict}`, `format: <JSON schema>` for
explanations (002's schema; Ollama's structured outputs), `keep_alive` from
`model.idle_unload_secs`. Prompts and parsing stay in core. Settings: `server.engine =
"ollama"`, `server.ollama_url` (default `http://127.0.0.1:11434`), `server.ollama_model`
(required), `server.ollama_translate_model` (optional, else the same model). Language rules and
local translation-only models do not apply with Ollama (info says so). No memory check: Ollama
manages its memory; its errors map to `engine_unavailable`/`memory`. Requests use reqwest from
the worker thread through a current-thread tokio runtime owned by the engine.

**Rationale**: architecture.md §2/§6 and spec US4; one prompt source.

**Alternatives considered**: Ollama's OpenAI-compatible endpoint (no JSON-schema `format`
equivalent in all versions; `/api/chat` is Ollama's stable native API).

## R10. CLI as client

**Decision**: settings `remote.url` and `remote.token`; per command `--server <URL>`,
`--token <T>` and `--local` (ignore the configured server). With a server in use, `translate`
and `explain` go through `RemoteBackend`; `lookup`/`suggest` stay local (FR-025). Connection
timeout 3 s, then: `error: server <url> is unreachable; translating needs the server or a local
model (use --local)` and exit 6; `explain` prints local dictionary entries first (FR-024).
`offlinegloss server check [URL]` prints reachability, token status, versions, engine, models,
dictionaries, operations. Plain `http://` to a non-loopback host prints one warning per run that
the token is sent unencrypted. Interactive `translate -i` keeps one connection pool.

`config.toml` is written with mode 0600 on Unix once it holds `remote.token`.

**Version differences**: when an endpoint answers `404 not_found` for its path (an older
server), `RemoteBackend` reads `/v1/health` and reports `the server at <url> (OfflineGloss
<version>) does not offer <operation>; update OfflineGloss on the server`. No extra request is
made in the normal case.

**Rationale**: constitution III requires dictionary-only fallback; `--local` covers the user who
wants the local model instead.

## R11. History of remote requests

**Decision**: user database migration adds `ai_history.server TEXT NULL` (host:port; NULL for
local). `history list/show` print `via <server>` for such items; JSON gains `server`.

**Rationale**: FR-027 (the server is named as the source); a column keeps `model_id` clean.

## R12. `docs/api.md` examples tested

**Decision**: each example in `docs/api.md` is a fenced `sh` block with one `curl` command
followed by a fenced `json` block with the response, both preceded by an HTML comment
`<!-- example: <name> -->`. A test (`crates/server/tests/api_doc.rs`) parses them, sends the
request to the in-process router with a scripted engine and fixture dictionaries, and compares
the response with the documented JSON: same keys and types everywhere, same values except fields
listed as variable (timings, versions, token). SSE examples compare the event names in order.

**Rationale**: constitution IV ("examples exercised by tests"), SC-002.

## R13. Tests without models or network

**Decision**:
- **Router tests**: axum `oneshot` for every endpoint, auth, browser protection, size limit,
  SSE framing, busy, disconnect cancellation, idle unload, shutdown (scripted slow engine).
- **Contract test**: `RemoteBackend` against the server on `127.0.0.1:0` with `ScriptedEngine`;
  the same suite runs with the own-engine path and with the Ollama path against a fake Ollama
  (an axum app that streams scripted `/api/chat` NDJSON) (FR-029, SC-009).
- **CLI tests**: `--server` against a spawned `offlinegloss serve` (dev-fixtures build), server
  stopped → fallback and exit 6, Ctrl-C, `server check`, history `via`.
- **MCP tests**: spawn `offlinegloss mcp`, speak JSON-RPC over stdio (initialize, tools/list,
  tools/call for each tool); HTTP MCP through the in-process server.
- **Privacy test**: run a session with marker strings and assert they appear in no file under
  the server's data dir and not in its log (SC-007).
- **Compatibility test**: recorded v1 client requests/responses replayed against the server
  (SC-010).

## R14. Logging

**Decision**: one line per request on stderr: time, operation, status, duration, model; no
query, text, word or result. `--quiet` turns it off. No log files.

**Rationale**: FR-007, constitution I.
