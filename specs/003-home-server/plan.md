# Implementation Plan: Home Server — HTTP API and MCP

**Branch**: `003-home-server` | **Date**: 2026-12-14 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/003-home-server/spec.md`

## Summary

`offlinegloss serve` offers OfflineGloss's operations (dictionary lookup and suggest, translate,
explain, info) to other programs in two ways over one core: a versioned HTTP API (JSON, optional
SSE streaming, bearer token) for apps (the CLI on another machine, the GUI and Android apps,
Blossom, scripts), and MCP tools for AI agents, over stdio (`offlinegloss mcp`) and over HTTP on
the server. The model logic that the CLI has today (model roles, language rules, lazy load,
memory check, idle unload) moves into a core `LocalBackend`, so CLI, server and MCP behave the
same; a `RemoteBackend` lets the CLI and `offlinegloss mcp` use a server. Ollama can replace the
server's own model as the generation engine. Prompts, dictionaries and checks stay inside
OfflineGloss (black box). Details: [research.md](research.md).

## Technical Context

**Language/Version**: Rust stable, edition 2024, MSRV 1.85 (workspace).

**Primary Dependencies**: existing — tokio, reqwest (rustls), serde, rusqlite, llama-cpp-2;
`axum` 0.8 moves from a test dependency to `crates/server`; new: `rmcp` 3.x (official MCP SDK,
pinned after spike S1), `getrandom` (token). No TLS library on the server (constitution VI).

**Storage**: `config.toml` (new `server.*`, `remote.*` keys); token file
`<data>/server/token` (0600); user database migration 3 (`ai_history.server`). The server
stores nothing per request.

**Testing**: `cargo test`; axum `oneshot` router tests; contract test `RemoteBackend` ↔
in-process server with `ScriptedEngine`, repeated with a fake Ollama; CLI tests against a
spawned `serve`; MCP tests over stdio and HTTP; `docs/api.md` examples executed by a test.
No real model or network in CI (constitution V).

**Target Platform**: server on Linux and macOS desktops; clients: CLI (Linux, macOS), later the
GUI (004) and Android (005); MCP hosts on the same machine (stdio) or the network (HTTP).

**Project Type**: Cargo workspace — library crates + CLI binary; new library crate `server`.

**Performance Goals**: first streamed words on a LAN client at most 0.5 s later than on the
server (SC-003); lookups under 0.5 s during generation (SC-004); cancellation within 1 s
(SC-005); unreachable server reported within 5 s (SC-006).

**Constraints**: offline-capable (MCP stdio needs no network); server listens on loopback by
default; no request text stored or logged; one generation at a time; additive-only API v1;
core stays free of HTTP and async crates.

**Scale/Scope**: a household: a few clients, one model in memory, requests one at a time.
~6 endpoints, 5 MCP tools, 4 new CLI commands/options groups.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-checked after Phase 1 design.*

| Principle | Check | Result |
|---|---|---|
| I. Privacy & Offline First | text leaves the device only to the user-configured server (`remote.url`); the server keeps and logs no request text (FR-007, R14) and contacts nothing else except a user-configured Ollama; `offlinegloss mcp` works offline | PASS |
| II. UI-Independent Core | wire types (`core::api`), the `Backend` trait and `LocalBackend` live in core with serde only — no axum, reqwest or tokio in core; prompts stay in core and the server and MCP reuse them; every capability is reachable from the CLI (`serve`, `mcp`, `server check`) | PASS |
| III. Graceful Degradation | unreachable server → dictionary-only with a clear message (FR-024); lookups never wait for generation; lazy load, memory check and idle unload on the server as locally; all generation cancellable, including by client disconnect | PASS |
| IV. Stable Server Contract | `/v1`, additive-only, stable error codes, non-streaming first-class, bearer token, `--no-auth` only on loopback and never for web pages (R6), every endpoint in `docs/api.md` with examples executed by tests (R12) | PASS |
| V. Deterministic Testing | scripted engine and fake Ollama; shared contract test between server and `RemoteBackend` (R13); no model or network in CI | PASS |
| VI. Simplicity | new crate `server` is the one the constitution lists; new protocol MCP and dependency `rmcp` justified below; no TLS, accounts, plugins or discovery | PASS (with Complexity Tracking) |

**Post-design re-check (after Phase 1)**: PASS. The `Backend` refactor moves existing CLI code
into core rather than adding a layer; MCP adds one dependency behind a spike with a hand-written
fallback.

## Project Structure

### Documentation (this feature)

```text
specs/003-home-server/
├── plan.md
├── research.md          # R1–R14, spike S1 (MCP)
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── http-api.md      # basis of docs/api.md
│   ├── mcp-tools.md
│   └── cli.md
└── tasks.md             # /speckit-tasks
```

### Source Code (repository root)

```text
crates/core/src/
├── api.rs               # NEW: wire types, ErrorCode, Operation, API_VERSION, error mapping
├── backend.rs           # NEW: Backend trait, StreamEvent, BackendInfo
├── backend/local.rs     # NEW: LocalBackend (model choice, EngineLoader, cache, idle unload) — from cli/src/engine.rs
├── settings.rs          # server.*, remote.* keys
├── userdata/db.rs       # migration 3: ai_history.server
└── userdata/ai_history.rs
crates/llama/src/        # EngineLoader impl for llama.cpp
crates/remote/src/
├── backend.rs           # NEW: RemoteBackend (reqwest), SSE reader, error mapping
└── lib.rs
crates/server/           # NEW crate offlinegloss-server
├── src/lib.rs           # router(), ServerConfig, run()
├── src/routes.rs        # /v1/* handlers, auth + browser-protection middleware, body limit
├── src/sse.rs           # event stream with drop-guard cancellation
├── src/worker.rs        # generation worker thread, permit, queue wait
├── src/ollama.rs        # OllamaBackend (Backend) + OllamaEngine (LlmEngine)
├── src/mcp.rs           # MCP tools (rmcp): stdio + streamable HTTP service
├── src/token.rs         # token file, constant-time compare
└── tests/               # router, contract, ollama (fake), mcp, api_doc, privacy
crates/cli/src/cmd/
├── serve.rs             # NEW: serve
├── server.rs            # NEW: server check | token
├── mcp.rs               # NEW: mcp
├── translate.rs, explain.rs   # via Backend; --server/--token/--local
└── history.rs           # via <server>
crates/cli/src/engine.rs # shrinks to backend selection (local | remote)
docs/api.md              # NEW (examples tested)
docs/server.md           # NEW: running the server, LAN, Caddy, Tailscale, systemd user unit, MCP hosts
docs/cli.md, README.md   # updated
```

**Structure Decision**: one new crate (`server`) as named in the constitution; the remote client
grows in `remote`; the shared logic moves from the CLI into core (`backend`).

## Phases (for /speckit-tasks)

1. **Setup**: `crates/server` skeleton; workspace dependencies (axum to normal deps, rmcp,
   getrandom); spike S1 (MCP) recorded in research.md.
2. **Foundation**: `core::api` types and error mapping; `Backend` trait; `LocalBackend` by
   moving `cli/src/engine.rs` logic into core with `EngineLoader` (llama, scripted); CLI
   `translate`/`explain`/`eval` switched to it with all existing tests passing unchanged;
   settings keys; migration 3.
3. **US1 + US2 (P1)**: server router, auth, worker, SSE, info/health/lookup/suggest/translate/
   explain; token command; `serve`; `RemoteBackend`; CLI `--server`/`--token`/`--local`,
   fallback, `server check`, history `via`; contract test; `docs/api.md` with tested examples;
   privacy test.
4. **US3 (P2)**: MCP tools over stdio (`offlinegloss mcp`) and HTTP (`/mcp`); tests; MCP host
   setup in docs.
5. **US4 (P3)**: Ollama engine; fake-Ollama contract run; manual check with real Ollama.
6. **Polish**: `docs/server.md`, `docs/cli.md`, README, roadmap; quickstart end to end on two
   machines.

## Complexity Tracking

| Violation / addition | Why Needed | Simpler Alternative Rejected Because |
|-----------|------------|-------------------------------------|
| New protocol: MCP (stdio + HTTP) | the user's decision: AI agents (Copilot, Claude, other hosts) use OfflineGloss as tools; one integration covers all hosts | per-host plugins (many integrations); HTTP API only (agents cannot use it without custom glue) |
| New dependency `rmcp` | tracks a fast-moving spec (2025-11-25 → 2026-07-28 changed the HTTP transport); maintained by the MCP project | hand-written JSON-RPC — kept as the fallback if spike S1 fails |
| `Backend` trait + `LocalBackend` in core | constitution II names it; the server and `mcp` need the CLI's model logic exactly (FR-003, FR-023) | duplicating `cli/src/engine.rs` in the server (drift); a remote `LlmEngine` (prompts would run on the client) |
| User DB migration 3 | FR-027: history names the server | encoding the server in `model_id` (breaks model statistics and filters) |
