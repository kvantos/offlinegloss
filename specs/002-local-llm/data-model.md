# Data Model: Local AI Translation and Word Explanation (002)

Builds on [001's data model](../001-dictionary-lookup/data-model.md). New storage:

```
<data>/
├── user.db                     # + tables models, ai_history (migration 2)
├── models.cache.json           # last fetched model catalog (offline listing)
├── models/
│   ├── qwen3.5-2b-q4km.gguf     # catalog models: <id>.gguf, never modified after install
│   └── .partial/               # in-progress downloads (*.part)
└── eval/
    └── 2026-12-07T10-00-00-gemma-4-e2b-q4km.md   # evaluation reports (+ .jsonl)
```

Imported model files are **not** copied: `user.db` records their absolute path (FR-005, "never
modified"); if the file disappears the model shows as `broken`.

## 1. Model catalog (`models.json`, format 1): `CatalogModel`

A built-in copy is compiled into `offlinegloss-core` (so `model catalog` works before any
network access); a newer published copy, if fetched, replaces it in `models.cache.json`
(research R6). Schema: [contracts/models-catalog.schema.json](contracts/models-catalog.schema.json).

| field | example | rules |
|---|---|---|
| `id` | `gemma-4-e2b-q4km` | `[a-z0-9.-]{2,64}`, unique |
| `name` | `Gemma 4 E2B (4-bit)` | non-empty |
| `family`, `params_b` | `gemma4`, `2.0` | informational |
| `version` | `2026-03-02` | upstream release date or revision date |
| `file_size` | `3106738272` | bytes, ≥ 1 |
| `sha256` | 64 hex | of the `.gguf` file |
| `url` | `https://huggingface.co/<repo>/resolve/<commit>/<file>` | https only (loopback http for tests); pinned to a commit, never `main` |
| `mem_required` | `5100000000` | bytes needed at the default context (file + KV + compute + runtime), measured (R4) |
| `recommended_for` | `["desktop"]` | subset of `desktop`, `phone` |
| `langs` | `["zh","en","ru"]` | languages it is recommended for |
| `license`, `attribution`, `source_url` | `Apache-2.0`, `Google DeepMind; GGUF by Unsloth`, model card URL | required |
| `default` | `true` | recommended first choice for the model's main device class (the first entry of `recommended_for`); at most one per class |

### Device class and recommendation (FR-003)

`device_class` = `phone` on Android, else `desktop`. `recommended` = `device_class ∈
recommended_for` **and** `mem_required ≤ 0.6 × total RAM`.

## 2. `user.db` migration 2

### `models` (installed models): `Models`

| column | type | notes |
|---|---|---|
| `id` | TEXT PK | catalog id, or `file-<slug>` for imports |
| `origin` | TEXT NOT NULL | `catalog` \| `file` |
| `path` | TEXT NOT NULL | catalog: relative to `<data>/models`; file: absolute path |
| `name` | TEXT NOT NULL | catalog name, or GGUF `general.name`, or file stem |
| `version` | TEXT NOT NULL | catalog version; imports: `file-<mtime date>` |
| `file_size` | INTEGER NOT NULL | bytes at install/import time |
| `sha256` | TEXT NULL | catalog only (verified at install) |
| `meta` | TEXT NOT NULL | JSON: GGUF facts used for the memory estimate (`arch`, `n_layer`, `n_layer_kv`, `n_head_kv`, `key_length`, `value_length`, `n_ctx_train`, `has_chat_template`) |
| `installed_at` | TEXT NOT NULL | RFC 3339 |

The **active model** is `model.active` in `config.toml` (FR-029); if it names a model that is
not installed, no model is active.

Status (computed, not stored): `ready` (file present, size matches), `broken` (missing, size
changed, or unreadable header), `update_available` (catalog model whose catalog version differs).

### `ai_history` (translations and explanations, FR-025): `AiHistory`

| column | type | notes |
|---|---|---|
| `id` | INTEGER PK | |
| `kind` | TEXT NOT NULL | `translate` \| `explain` |
| `input` | TEXT NOT NULL | source text, or the word |
| `context` | TEXT NULL | explain: context sentence |
| `source_lang` | TEXT NOT NULL | `zh`/`en`/`ru` (detected or given) |
| `target_lang` | TEXT NOT NULL | translation target, or explanation language |
| `result` | TEXT NOT NULL | translate: the text; explain: JSON of `Explanation` (§5) |
| `model_id` | TEXT NOT NULL | model that produced it |
| `prompt_version` | INTEGER NOT NULL | `PROMPT_VERSION` at the time (FR-027) |
| `favorite` | INTEGER NOT NULL DEFAULT 0 | 0/1 |
| `created_at` | TEXT NOT NULL | RFC 3339 ms (same format as `history.last_at`) |

Index on `created_at`. Only completed results are stored (cancelled ones are not); the 001
`history.enabled` setting and `--no-history` apply. `history list` merges `history` (lookups)
and `ai_history` by time; `history clear` clears both, keeping AI items with `favorite = 1`; `history delete` gains `--id` for
`ai_history` rows. Favorites of AI results are the `favorite` flag (no join with `favorites`).

## 3. `config.toml` additions

```toml
[model]
active = "gemma-4-e2b-q4km"          # installed model id; absent = no active model
catalog_url = "https://…/models.json" # optional override of the published model catalog
idle_unload_secs = 300               # interactive sessions (FR-010); 0 = never unload
threads = 0                          # 0 = physical cores (R5)
context = 0                          # 0 = default for the device class (R4)

[translate]
target = "en"                        # default target language (FR-029)

[explain]
lang = "en"                          # explanation language
```

## 4. Memory estimate (FR-008, research R4)

```
need = mem_required                                # catalog models: measured peak + 10 % (R4)
need = file_size                                   # imported models: weights
     + kv_bytes(n_ctx)                             # n_layer_kv × n_ctx × n_head_kv × (key_len + value_len) × 2 B
     + max(0.7 × file_size, 512 MiB)               # compute buffers, repacked weights (R4)
available = OS "available" memory via sysinfo (Linux/Android: MemAvailable; macOS: free + inactive + purgeable)
```

| condition | action |
|---|---|
| `need ≤ 0.85 × available` | load |
| `0.85 × available < need ≤ available` | warn on stderr, load (interactive TTY: ask) |
| `need > available` | refuse, exit 7 `memory`, unless `--force-load` |

## 5. Core domain types (Rust, sketch)

```rust
pub struct ChatMessage { pub role: Role, pub content: String }        // Role: System | User | Assistant
pub struct GenRequest {
    pub messages: Vec<ChatMessage>,
    pub max_tokens: u32,
    pub temperature: f32,
    pub grammar: Option<String>,        // GBNF (local engine)
    pub json_schema: Option<serde_json::Value>, // same constraint for engines that take a schema (003)
}
pub enum GenEnd { Stop, MaxTokens, Cancelled }
pub struct GenOutcome { pub text: String, pub end: GenEnd, pub ttft_ms: u64, pub tokens: u32 }

/// Implemented by offlinegloss-llama (LlamaEngine) and test ScriptedEngine; 003 adds Ollama.
pub trait LlmEngine: Send + Sync {
    fn model_info(&self) -> &ModelInfo;
    fn generate(&self, req: &GenRequest, cancel: &CancelFlag,
                on_text: &mut dyn FnMut(&str)) -> Result<GenOutcome, LlmError>;
}

pub struct TranslateRequest { pub text: String, pub from: Option<Lang>, pub to: Lang }
pub struct Translation { pub text: String, pub from: Lang, pub to: Lang, pub model_id: String,
                         pub cancelled: bool, pub parts: u32 }

pub struct ExplainRequest { pub word: String, pub context: Option<String>, pub lang: Lang,
                            pub from: Option<Lang> }
pub struct Explanation {
    pub dictionary: Vec<LookupHit>,          // from 001 lookup
    pub backed_by_dictionary: bool,
    pub body: ExplanationBody,
}
pub enum ExplanationBody {
    Structured(StructuredExplanation),
    Unstructured { text: String },           // FR-020 fallback
}
pub struct StructuredExplanation {
    pub lemma: String, pub pos: String,                       // required
    pub pronunciation: Option<String>, pub meaning_in_context: Option<String>,
    pub senses: Vec<String>,                                   // ≥ 1
    pub examples: Vec<Example>, pub notes: Option<String>,
}
pub struct Example { pub source: String, pub translation: String }

pub enum LlmError { ModelNeeded, InsufficientMemory { need: u64, available: u64 },
                    ModelLoad(String), Cancelled, InvalidOutput { raw: String }, Engine(String) }
```

`translate`/`explain` orchestration (prompts, chunking, retry, parsing) lives in core
(`llm::service`) over `&dyn LlmEngine` (constitution II). Empty strings from the model for
optional fields become `None`; a structured result missing `lemma`, `pos` or all `senses` is
treated as invalid (retry, then fallback).

## 6. State transitions

### Model install (catalog)

```
not_installed ──install──▶ downloading (.part, resumable) ──sha256 ok──▶ installed (models row)
      ▲                         │ Ctrl-C: keep .part (status partial)       │
      │                         └ sha256 mismatch: delete .part, exit 4     │
      └────────────────────────── remove (delete file + row) ◀──────────────┘
installed ──catalog version differs──▶ update_available ──install──▶ installed (new file, old removed after success)
```

### Model lifecycle in a process

```
Unloaded ──first request──▶ MemoryCheck ──fits──▶ Loading (progress, cancellable) ──▶ Loaded
              │ refuse (exit 7)                       │ cancel → Unloaded (memory freed)
Loaded ──idle_unload_secs (interactive) / `:unload` / process exit──▶ Unloaded
```

### Explanation

```
lookup (001) ─▶ print dictionary ─▶ generate (grammar-constrained) ─parse ok─▶ Structured
                                         └ parse fail ─▶ retry (temp 0) ─ok─▶ Structured
                                                             └ fail ─▶ Unstructured (raw text)
```
