---

description: "Task list for feature 003 — Home Server (HTTP API and MCP)"
---

# Tasks: Home Server — HTTP API and MCP

**Input**: Design documents from `specs/003-home-server/`

**Prerequisites**: [plan.md](plan.md), [spec.md](spec.md), [research.md](research.md),
[data-model.md](data-model.md), [contracts/http-api.md](contracts/http-api.md),
[contracts/mcp-tools.md](contracts/mcp-tools.md), [contracts/cli.md](contracts/cli.md),
[quickstart.md](quickstart.md)

**Tests**: INCLUDED. Constitution V: no real model and no network in CI. Every story is tested
with `ScriptedEngine`, fixture dictionaries, an in-process server and a fake Ollama. Write each
story's tests first and confirm they fail before implementing.

**Organization**: by user story. Order follows dependencies: US2 (HTTP API, P1) before US1 (CLI
as client, P1), because the client needs the server; then US3 (MCP, P2), US4 (Ollama, P3).

**Citations**: `data-model.md §1 <key>` = settings; `§2` = stored data (token file,
`ai_history.server`); `§3 <Type>` = core types; `§4` = server state.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependency on incomplete tasks)
- **[Story]**: US1–US4 map to the user stories in spec.md

---

## Phase 1: Setup

- [X] T001 Spike S1 (research R8): in a scratch crate, an `rmcp` 3.x stdio server with one tool and the same tool behind its streamable HTTP service in axum 0.8 with a bearer-token middleware; check with Claude Code (stdio and HTTP) and GitHub Copilot in VS Code (stdio and HTTP) that tools list and calls work, that host cancellation reaches the tool, and which MCP revisions the pinned version speaks; record go/no-go, the pinned version and features in `specs/003-home-server/research.md` R8 (no-go → fallback: hand-written stdio MCP, HTTP MCP deferred; adjust US3 tasks)
- [X] T002 Create `crates/server` (`offlinegloss-server`): `Cargo.toml` (features `local` → `offlinegloss-llama`, `test-util`), `src/lib.rs`; add it to the workspace members in `Cargo.toml`; move `axum` to a normal workspace dependency; add `getrandom` and the `rmcp` version from T001 to `[workspace.dependencies]`
- [X] T003 [P] Wire the CLI to the server crate in `crates/cli/Cargo.toml`: dependency on `offlinegloss-server`, its `local` feature enabled by the CLI's `local` feature, `test-util` by `dev-fixtures`; check `cargo build -p offlinegloss-cli --no-default-features` still builds

---

## Phase 2: Foundational (blocking)

### Tests (write first)

- [X] T004 [P] Wire-type tests in `crates/core/tests/api.rs`: JSON round trip of every request/response type against the examples in `contracts/http-api.md`; unknown fields ignored on read; unknown error code reads as `internal`; `forbidden` and `payload_too_large` round-trip; `LlmError`/`CoreError` → `ErrorCode` mapping table of research R5 (data-model.md §3 ApiError.code, §3 Operation)
- [X] T005 [P] `LocalBackend` tests in `crates/core/tests/backend.rs` with `ScriptedEngine`: translate/explain results equal `service::translate`/`service::explain` for the same model; events in order `dictionary` (explain) → `meta` → `status` (on load) → `delta`… (translate); model choice by roles and language rules with notes (007); reload only when the chosen model changes; `unload_if_idle` releases the model only after `model.idle_unload_secs`; memory refusal maps to `memory`; cancel stops within one token (data-model.md §3 StreamEvent, §4 Loaded model)
- [X] T006 [P] Settings tests in `crates/core/src/settings.rs`: defaults and validation of `server.listen`, `server.engine`, `server.ollama_url`, `server.ollama_model`, `server.ollama_translate_model`, `server.queue_wait_secs`, `remote.url`, `remote.token`; file mode 0600 on save once `remote.token` is set (Unix) (data-model.md §1)
- [X] T007 [P] Migration test in `crates/core/tests/userdata.rs`: a database at version 2 migrates to 3 with `ai_history.server` NULL for old rows; insert/read with a server value (data-model.md §2 ai_history.server)

### Implementation

- [X] T008 `core::api` in `crates/core/src/api.rs`: `API_VERSION`, `Operation`, `BackendInfo`, request types (`TranslateApiRequest`, `ExplainApiRequest`, `LookupParams`, `SuggestParams`), `TranslateResult`, `ExplainResult`, `ApiError`, `ErrorCode` and the mapping from `LlmError`/`CoreError` (data-model.md §3 ApiError.code, §3 Operation, §3 BackendInfo)
- [X] T009 `Backend` trait (`info`, `translate`, `explain`, `unload_if_idle` with a no-op default), `StreamEvent`, `EngineLoader` in `crates/core/src/backend.rs` (research R2; data-model.md §3 StreamEvent)
- [X] T010 `LocalBackend` in `crates/core/src/backend/local.rs`: move model choice, memory check, load, reload, `unload_if_idle` and context selection from `crates/cli/src/engine.rs` (the idle timer stays with the caller: `translate -i` calls `unload_if_idle`); `info()` from the registry and dictionaries (data-model.md §4 Loaded model)
- [X] T011 [P] `EngineLoader` for llama.cpp in `crates/llama/src/lib.rs` and for `ScriptedEngine` in `crates/core/src/test_util/llm.rs` (honouring `OFFLINEGLOSS_TEST_ENGINE`); Ollama does not use `EngineLoader` (research R9)
- [X] T012 Switch `crates/cli/src/engine.rs`, `cmd/translate.rs`, `cmd/explain.rs` and `cmd/eval.rs` to `LocalBackend`; all existing CLI tests pass unchanged (behavior-preserving refactor; the only output change allowed is the new `notes` field in `translate --json` / `explain --json`, contracts/cli.md)
- [X] T013 [P] Settings keys in `crates/core/src/settings.rs` and `config get|set` support in `crates/cli/src/cmd/config.rs`, incl. `config get remote.token` printing `(set)` unless `--reveal` (data-model.md §1 `server.listen`, `server.engine`, `server.ollama_url`, `server.ollama_model`, `server.ollama_translate_model`, `server.queue_wait_secs`, `remote.url`, `remote.token`; contracts/cli.md `config`)
- [X] T014 [P] Migration 3 and the `server` field in `crates/core/src/userdata/db.rs` and `crates/core/src/userdata/ai_history.rs` (data-model.md §2 ai_history.server)

**Checkpoint**: CLI behaves exactly as before on top of `LocalBackend`; full CI green.

---

## Phase 3: User Story 2 — HTTP API for apps (Priority: P1)

**Goal**: `offlinegloss serve` answers the v1 API: health, info, lookup, suggest, translate,
explain; token; streaming; busy; cancellation; tested `docs/api.md`.

**Independent Test**: quickstart.md §3 (curl against `serve`).

### Tests (write first)

- [X] T015 [P] [US2] Router tests in `crates/server/tests/routes.rs` (axum `oneshot`, scripted engine, fixture dictionaries): every endpoint's success shape; health without token; 401 for missing/wrong token on every other path; 401 (not 400 or 413) when the token is wrong and the body is also bad; 400 `invalid_input` cases incl. POST without `Content-Type: application/json`; 403 `forbidden` for any `Origin` header (with and without a token, also `/v1/health`) and, with `--no-auth`, for a `Host` other than `127.0.0.1`/`localhost`/`[::1]`; no CORS headers in any response; 413 over 256 KiB; 10,000 Cyrillic characters escaped as `\uXXXX` accepted; 404 unknown path; `not_found` for an unknown `model`; `model_needed` with no model (contracts/http-api.md; research R5, R6; FR-011a, FR-012)
- [X] T016 [P] [US2] SSE tests in `crates/server/tests/stream.rs`: event order and framing for translate and explain (`status`, `meta`, `delta`, `dictionary`, `done`, `error`); `Accept: text/event-stream` equals `"stream": true`; error as last event (research R4)
- [X] T017 [P] [US2] Worker tests in `crates/server/tests/worker.rs`: second generation waits, then `busy` with `Retry-After` after `server.queue_wait_secs`; lookups answered while a generation runs (< 0.5 s with a slow scripted engine, SC-004); client disconnect stops the generation within 1 s (20 of 20, SC-005); a queued request whose client left never starts; the worker unloads the model after `model.idle_unload_secs` without jobs and the next request reloads it with a `status` event; graceful shutdown: SIGTERM during a stream ends it with an `error` event and `run()` returns within a few seconds (FR-009) (data-model.md §1 server.queue_wait_secs, §4 Generation worker)
- [X] T018 [P] [US2] Token tests in `crates/server/src/token.rs`: created with 43 chars and mode 0600, reused on restart, replaced by `new`; constant-time compare; `--no-auth` refused for non-loopback listen addresses (data-model.md §2 Server token, §1 server.listen; FR-011)
- [X] T019 [P] [US2] Privacy test in `crates/server/tests/privacy.rs`: a session with marker strings in text, word, context and results; the markers appear in no file under the data dir and not in the captured log (SC-007, FR-007)
- [X] T020 [P] [US2] `docs/api.md` example test in `crates/server/tests/api_doc.rs`: parse every `<!-- example: … -->` curl/json pair, run it against the router, compare keys/types and stable values; SSE examples by event order (research R12, SC-002)
- [X] T021 [P] [US2] Compatibility test in `crates/server/tests/compat.rs`: recorded v1 requests and responses (fixtures under `crates/server/tests/fixtures/v1/`) still accepted and still contain every recorded field (SC-010)

### Implementation

- [X] T022 [US2] Token file and compare in `crates/server/src/token.rs` (research R6; data-model.md §2 Server token)
- [X] T023 [US2] Generation worker in `crates/server/src/worker.rs`: thread owning a `Box<dyn Backend>`, bounded job queue, one permit with queue wait, drop-guard cancellation, job wait with timeout `model.idle_unload_secs` → `unload_if_idle`; public so `offlinegloss mcp` reuses it (research R3; data-model.md §4 Generation worker)
- [X] T024 [US2] SSE response with drop guard in `crates/server/src/sse.rs` (research R4)
- [X] T025 [US2] Router in `crates/server/src/routes.rs`: `/v1/health`, `/v1/info`, `/v1/dict/lookup`, `/v1/dict/suggest` (blocking pool, read-only connection), `/v1/translate`, `/v1/explain`; auth middleware; browser-protection middleware (`Origin`, `Host` with `--no-auth`, JSON content type; no CORS); 256 KiB body limit; error responses (contracts/http-api.md; research R5, R6; FR-011a)
- [X] T026 [US2] `ServerConfig` and `run()` in `crates/server/src/lib.rs`: listen addresses, graceful shutdown on Ctrl-C/SIGTERM (FR-009), request log line without text (research R14) (data-model.md §1 server.listen, server.queue_wait_secs)
- [X] T027 [US2] `offlinegloss serve` in `crates/cli/src/cmd/serve.rs` and `main.rs`: flags, startup output (addresses as given; for `0.0.0.0` the hint to use the machine's network address, research R7), errors (port in use, `--no-auth`) per contracts/cli.md `serve`
- [X] T028 [P] [US2] `offlinegloss server token [--new]` in `crates/cli/src/cmd/server.rs` (contracts/cli.md)
- [X] T029 [US2] Write `docs/api.md` from contracts/http-api.md with runnable curl examples in the tested format (research R12)
- [X] T030 [US2] Manual check quickstart.md §3 with a real model on this laptop; note results in `specs/003-home-server/quickstart.md`

**Checkpoint**: any HTTP client can use the server; Blossom and the GUI have their contract.

---

## Phase 4: User Story 1 — CLI on another computer (Priority: P1)

**Goal**: `translate`/`explain` run on a configured server; fallback, check command, history.

**Independent Test**: quickstart.md §2.

### Tests (write first)

- [X] T031 [P] [US1] Contract test in `crates/remote/tests/contract.rs`: `RemoteBackend` against the in-process server on `127.0.0.1:0` gives the same results and events as `LocalBackend` for the same scripted engine; error codes map back; unreachable within 3 s; cancel closes the stream and the server stops; an operation the server lacks (404 on its path) gives the "does not offer … update OfflineGloss on the server" error with the server version (FR-029; constitution V; research R10)
- [X] T032 [P] [US1] CLI tests in `crates/cli/tests/server_client.rs` against a spawned `offlinegloss serve` (dev-fixtures): `translate`/`explain` with `remote.*` and with `--server/--token`; header `@ host:port`; `--json` `server`; notes from the server; `--local`; wrong token exit 2 with hint; server stopped → exit 6 within 5 s and local dictionary entries for `explain` (SC-006); `busy` exit 6; `--force-load` with `--server` exit 2; with `remote.url` pointing at a stopped server `lookup` and `suggest` still answer from local dictionaries (FR-025); `--json` has `notes`; plain-http warning for a non-loopback host; Ctrl-C exit 130 and the server log shows the request ended (contracts/cli.md `translate` / `explain` with a server)
- [X] T033 [P] [US1] `server check` tests in `crates/cli/tests/server_client.rs`: reachable/accepted output, unreachable exit 3, wrong token exit 2, `--json` shape (contracts/cli.md `server check`)
- [X] T034 [P] [US1] History tests in `crates/cli/tests/history.rs`: items made through a server show `via host:port` and JSON `server`; the server's data dir has no history rows (data-model.md §2 ai_history.server; FR-027)

### Implementation

- [X] T035 [US1] `RemoteBackend` and SSE reader in `crates/remote/src/backend.rs`: reqwest with rustls, 3 s connect timeout, events → `StreamEvent`, `ApiError` → `LlmError`, cancel by dropping the response; on 404 for an operation's path read `/v1/health` and report the missing operation with the server version (research R10)
- [X] T036 [US1] Backend selection in `crates/cli/src/engine.rs`: `--local` > `--server`/`--token` > `remote.*` > local; refuse local-only flags with a server; plain-http warning (data-model.md §1 remote.url, remote.token)
- [X] T037 [US1] `translate` (incl. `-i`) and `explain` through the selected backend in `crates/cli/src/cmd/translate.rs` and `cmd/explain.rs`: header and JSON `server` and `notes`, unreachable/busy/older-server messages, exit codes per research R5, dictionary-only fallback for `explain` (FR-024, FR-028)
- [X] T038 [US1] History `via` in `crates/cli/src/cmd/history.rs` and recording `server` on save (data-model.md §2 ai_history.server)
- [X] T039 [US1] `offlinegloss server check` in `crates/cli/src/cmd/server.rs` (contracts/cli.md)
- [X] T040 [US1] Manual check quickstart.md §2 on two machines (or the laptop plus a second user account on another port), incl. SC-003 timing; note results in `specs/003-home-server/quickstart.md`

**Checkpoint**: the laptop uses the desktop's model; MVP of the feature.

---

## Phase 5: User Story 3 — MCP for AI agents (Priority: P2)

**Goal**: the same operations as MCP tools over stdio and over HTTP.

**Independent Test**: quickstart.md §4.

### Tests (write first)

- [X] T041 [P] [US3] Stdio MCP tests in `crates/cli/tests/mcp.rs`: spawn `offlinegloss mcp`, JSON-RPC initialize, `tools/list` names/descriptions/schemas, `tools/call` for each tool equals the HTTP API result; bad arguments → `isError` result naming the argument; no model → `model_needed` result while `lookup` works; with `remote.url` set, translate runs on the server; two translate calls sent at once run one after the other (or the second gets a `busy` error result), never in parallel; cancellation stops generation (contracts/mcp-tools.md; research R3)
- [X] T042 [P] [US3] HTTP MCP tests in `crates/server/tests/mcp_http.rs`: `/mcp` requires the token; a request with an `Origin` header gets 403; same tools and results as stdio (FR-022, FR-011a)

### Implementation

- [X] T043 [US3] MCP tools in `crates/server/src/mcp.rs` on the generation worker (T023, for a local backend) or a `RemoteBackend`, plus dictionary access: lookup, suggest, translate, explain, info; structured content + text rendering; error results; progress and cancellation (contracts/mcp-tools.md; research R8)
- [X] T044 [US3] Stdio transport and `offlinegloss mcp [--local] [--server] [--token]` in `crates/cli/src/cmd/mcp.rs` (logs to stderr only; exit 0 on EOF)
- [X] T045 [US3] Mount the streamable HTTP MCP service at `/mcp` behind the auth middleware in `crates/server/src/routes.rs`
- [X] T046 [US3] Manual check quickstart.md §4 with Claude Code and GitHub Copilot (stdio and HTTP); note results (SC-008)

---

## Phase 6: User Story 4 — Ollama as the engine (Priority: P3)

**Goal**: `serve --engine ollama` with the same API and tools.

**Independent Test**: quickstart.md §5.

### Tests (write first)

- [X] T047 [P] [US4] Fake Ollama in `crates/server/tests/common/fake_ollama.rs` (axum app streaming scripted `/api/chat` NDJSON, recording requests) and the contract suite of T031 run a second time against a server using `OllamaBackend` with it (SC-009)
- [X] T048 [P] [US4] Ollama engine tests in `crates/server/tests/ollama.rs`: request has `stream`, `think: false`, options, `format` = the explanation JSON schema for explain, `keep_alive`; Ollama down → `engine_unavailable`, unknown model → `engine_unavailable` naming it, out-of-memory message → `memory`; cancel closes the request; translate uses `ollama_translate_model` (else `ollama_model`), explain `ollama_model`; a request `model` naming neither → `not_found`; `model_reason` is `ollama`; info shows `ollama` and the model(s) with roles (data-model.md §1 server.ollama_url, server.ollama_model, server.ollama_translate_model)

### Implementation

- [X] T049 [US4] `OllamaBackend` (implements `Backend`: model per operation, notes, info) and `OllamaEngine` (implements `LlmEngine`, `/api/chat`) in `crates/server/src/ollama.rs` (research R9; data-model.md §1 `server.ollama_url`, `server.ollama_model`, `server.ollama_translate_model`)
- [X] T050 [US4] Engine selection in `crates/server/src/lib.rs` and `serve` flags `--engine`, `--ollama-url`, `--ollama-model`, `--ollama-translate-model` in `crates/cli/src/cmd/serve.rs`; `--engine ollama` without a model → exit 2 (data-model.md §1 server.engine)
- [X] T051 [US4] Manual check quickstart.md §5 with a real Ollama; note results

---

## Phase 7: Polish & Cross-Cutting Concerns

- [X] T052 [P] `docs/server.md`: running the server, home network, Caddy and Tailscale for remote access, a systemd user unit, MCP host setup (Claude Code, Copilot), token handling (FR-013)
- [X] T053 [P] `docs/cli.md`: `serve`, `server check|token`, `mcp`, `--server/--token/--local`, history `via`, new config keys; README: home server and MCP section
- [X] T054 [P] CI: add `crates/server` to the existing jobs; the `--no-default-features` job also runs the MCP stdio `lookup` test (FR-030); LLM smoke workflow (`.github/workflows/llm-smoke.yml`) gains a step that runs `serve` with the imported model and one `translate` through `--server`
- [X] T055 Run all of quickstart.md end to end and note results; `docs/roadmap.md`: mark 003 implemented

---

## Dependencies & Execution Order

- **Setup (Phase 1)**: T001 (spike) decides the MCP tasks; T002 before everything in
  `crates/server`.
- **Foundational (Phase 2)**: blocks all stories. T012 (CLI on `LocalBackend`) must keep every
  existing test green before Phase 3 starts.
- **US2 (Phase 3)**: needs Phase 2.
- **US1 (Phase 4)**: needs US2's server (T022–T027) for its tests.
- **US3 (Phase 5)**: needs Phase 2 for stdio; T045 needs the router (T025); T041's remote case
  needs T035.
- **US4 (Phase 6)**: needs Phase 3 (server) and T031's contract suite.
- **Polish (Phase 7)**: after the stories it documents.

### Within each story

Tests first (must fail), then core, then server/remote, then CLI, then the manual check.

## Parallel Examples

```text
# Phase 2 tests together:
T004 core/tests/api.rs   T005 core/tests/backend.rs   T006 settings.rs   T007 core/tests/userdata.rs

# US2 tests together:
T015 routes.rs   T016 stream.rs   T017 worker.rs   T018 token.rs   T019 privacy.rs   T020 api_doc.rs   T021 compat.rs

# US1 tests together:
T031 remote contract.rs   T032/T033 cli server_client.rs   T034 cli history.rs
```

## Implementation Strategy

1. **Foundation**: `core::api`, `Backend`, `LocalBackend`; the CLI unchanged on top.
2. **MVP**: US2 + US1 — server, documented API, CLI client. Blossom and the GUI can start.
3. **US3**: MCP (stdio first, then HTTP).
4. **US4**: Ollama.
5. Polish and the two-machine quickstart.
