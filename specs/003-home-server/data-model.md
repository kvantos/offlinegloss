# Data Model: Home Server — HTTP API and MCP

Wire shapes are in [contracts/http-api.md](contracts/http-api.md); this file names the types,
settings and stored data.

## 1. Settings (`config.toml`, additions)

| Key | Type | Default | Used by |
|---|---|---|---|
| `server.listen` | list of `addr:port` | `["127.0.0.1:7737"]` | `serve` (R7) |
| `server.engine` | `local` \| `ollama` | `local` | `serve` (R9) |
| `server.ollama_url` | URL | `http://127.0.0.1:11434` | `serve` with Ollama |
| `server.ollama_model` | string | empty (required for `ollama`) | `serve` with Ollama |
| `server.ollama_translate_model` | string | empty = `ollama_model` | `serve` with Ollama |
| `server.queue_wait_secs` | integer 0–300 | `10` | `serve` (R3) |
| `remote.url` | `http(s)://host:port` | empty = no server | CLI, `mcp` (R10) |
| `remote.token` | string | empty | CLI, `mcp` |

Validation: `server.listen` addresses parse as socket addresses; `server.engine = "ollama"`
needs `server.ollama_model` at `serve` time (usage error otherwise); `remote.url` scheme is
`http` or `https`. `config.toml` is saved with mode 0600 on Unix when `remote.token` is set.
Model settings (`model.*`, `translate.model`, `model.by_language`) apply to the server's
own engine unchanged (FR-003).

**`server.listen`** constraint: `--no-auth` only when every address is loopback (FR-011).

## 2. Stored data

- **Server token**: `<data_dir>/server/token`, one line, 43 characters (32 bytes base64url),
  mode 0600; created on first `serve`; replaced by `server token --new` (R6).
- **`ai_history.server`** (migration 3): `TEXT NULL`, `host:port` of the server that produced
  the item; NULL for local items (R11). Existing rows stay NULL.
- The server stores nothing per request (FR-007).

## 3. Core types (`core::api`, `core::backend`)

```rust
pub const API_VERSION: u32 = 1;

pub enum Operation { Lookup, Suggest, Translate, Explain }        // + WriteCheck (008) …
// info and health are always offered and not listed in `operations`.

pub struct BackendInfo {
    pub engine: EngineInfo,              // { kind: "local" | "ollama", url?: String }
    pub models: Vec<ModelRole>,          // { id, name, kind, roles: ["explain","translate","lang:zh"] }
    pub languages: Vec<Lang>,
    pub dictionaries: Vec<DictInfo>,     // { id, name, langs, license, entries }
    pub operations: Vec<Operation>,
}

pub enum StreamEvent {
    Status { state: LoadState, model: String, progress: Option<f32> },  // loading | loaded
    Meta { model: String, model_reason: String, notes: Vec<String>, detected_from: Option<Lang> },
    Dictionary { entries: Vec<EntryHit> },
    Delta { text: String },
}

pub struct TranslateResult { /* = CLI translate --json: text, from, to, detected, model,
                                 model_reason, notes, parts, ms */ }
pub struct ExplainResult   { /* = CLI explain --json: word, context, lang, from, model,
                                 model_reason, notes, dictionary, backed_by_dictionary,
                                 explanation */ }

pub struct ApiError { pub code: ErrorCode, pub message: String, pub retry_after: Option<u32> }
pub enum ErrorCode { InvalidInput, Unauthorized, Forbidden, NotFound, PayloadTooLarge,
                     ModelNeeded, EngineUnavailable, Memory, Busy, Cancelled, Internal }
```

`ErrorCode` serializes snake_case; unknown codes from a newer server deserialize to `Internal`
on the client (additive rule). All response structs ignore unknown fields on the client side
(FR-014). `LlmError`/`CoreError` map to `ErrorCode` in one function in core.

`Backend` trait: see research R2 (`info`, `translate`, `explain`, `unload_if_idle`).
Implementations: `LocalBackend` (core), `OllamaBackend` (server, R9), `RemoteBackend` (remote).
`EngineLoader` (core trait, used by `LocalBackend` only): `load(&InstalledModel, n_ctx,
progress, cancel) -> Box<dyn LlmEngine>`; implemented by `crates/llama` and `ScriptedEngine`
(test-util). `OllamaEngine` implements `LlmEngine` and is owned by `OllamaBackend`.

## 4. Server state (in memory)

- **Generation worker**: one thread owning the backend (`LocalBackend` or `OllamaBackend`); job
  queue (bounded, 16); one permit. Job = request + `CancelFlag` + event sender + drop guard. The
  worker waits for a job with a timeout of `model.idle_unload_secs` and calls
  `unload_if_idle` when it ends. `offlinegloss mcp` (stdio) runs the same worker.
- **Loaded model**: at most one; reloaded when a request's chosen model differs; unloaded after
  `model.idle_unload_secs` without a generation (002 behavior).
- **Dictionaries**: opened once per lookup on a blocking thread from a read-only connection;
  dictionary changes made with the CLI while the server runs are seen by the next request.

States of a generation job: `queued → running → done | error | cancelled`; `queued → busy`
after `server.queue_wait_secs`; `queued → dropped` when the client goes away first.
