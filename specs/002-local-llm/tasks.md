---

description: "Task list for feature 002 — Local AI Translation and Word Explanation"
---

# Tasks: Local AI Translation and Word Explanation

**Input**: Design documents from `specs/002-local-llm/`

**Prerequisites**: [plan.md](plan.md), [spec.md](spec.md), [research.md](research.md),
[data-model.md](data-model.md), [contracts/cli.md](contracts/cli.md),
[contracts/models-catalog.schema.json](contracts/models-catalog.schema.json), [quickstart.md](quickstart.md)

**Tests**: INCLUDED. Constitution principle V requires unit tests for prompt rendering, output
parsing and fallback, and forbids a real model or network in CI: every story is tested with
`ScriptedEngine`, prompt/grammar snapshots and recorded fixtures (research R13). Write each
story's tests first and confirm they fail before implementing.

**Organization**: Tasks are grouped by user story so each story can be implemented and verified
independently.

**Citations**: `data-model.md §1 CatalogModel.<field>` = model catalog fields; `§2 Models.<col>` and
`§2 AiHistory.<col>` = `user.db` tables; `§3 config <section>.<key>` = `config.toml`; `§4` =
memory estimate; `§5 <Type>.<field>` = core domain types.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependency on incomplete tasks)
- **[Story]**: US1–US4 map to the user stories in spec.md
- Paths are relative to the repository root (Cargo workspace, see plan.md "Source Code")

---

## Phase 1: Setup (Shared Infrastructure)

**Purpose**: macOS go/no-go, new crate, dependencies, CI

- [X] T001 Add feature `metal = ["llama-cpp-2/metal"]` to `spikes/llm/Cargo.toml`, then add `.github/workflows/llm-smoke.yml` (`workflow_dispatch` only for now) with job `macos-spike` on `macos-latest`: install cmake, build `spikes/llm` with `--features metal`, download Qwen3.5 0.8B Q4_K_M from its pinned Hugging Face URL, run the spike's quick set, upload `results.jsonl` as an artifact (research "Go / no-go", R1)
- [ ] T002 Run the `macos-spike` job, then record the macOS numbers (build ok, load, peak RAM, first token, tokens/s, translations in target language, JSON valid) in `specs/002-local-llm/research.md` under "Go / no-go" and R1; if it fails, stop and revisit plan.md before merging Story 1
- [X] T003 Add workspace dependencies in `Cargo.toml`: `llama-cpp-2 = { version = "=0.1.161", default-features = false, features = ["common"] }`, `minijinja = { version = "3.1", features = ["loop_controls"] }`, `minijinja-contrib = { version = "3.1", features = ["pycompat"] }`, `sysinfo` (memory + CPU only, default features off); add member `crates/llama` (research R1, R7, R4)
- [X] T004 [P] Create `crates/llama` skeleton: package `offlinegloss-llama` (deps offlinegloss-core, llama-cpp-2, minijinja, minijinja-contrib; target-specific features `metal` on macOS and `android-static-stdcxx` on Android); `src/lib.rs`, `src/engine.rs`, `src/template.rs` stubs; `[lints] workspace = true` (plan.md Project Structure)
- [X] T005 [P] Add CLI cargo feature `local` (default on) → optional dep `offlinegloss-llama` in `crates/cli/Cargo.toml`; `dev-fixtures` additionally enables the scripted engine (contracts/cli.md intro, research R13)
- [X] T006 [P] Declare new core modules (empty stubs) in `crates/core/src/lib.rs`: `sysmem`, `llm::{mod, gguf, memory, catalog, registry, install, prompt, grammar, explain, translate, service, eval}`, `userdata::ai_history`; add `sysinfo` to `crates/core/Cargo.toml`
- [X] T007 [P] Update `.github/workflows/ci.yml`: install `cmake` on Linux/macOS jobs; add job `android-llama` building `offlinegloss-llama` with `cargo ndk --platform 26 -t arm64-v8a build -p offlinegloss-llama` (research R13)
- [X] T008 Verify `cargo build --workspace`, `cargo build -p offlinegloss-cli --no-default-features` and `cargo clippy --workspace --all-targets -- -D warnings` pass on the skeleton

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: `LlmEngine` trait and types, scripted engine, memory/CPU info, language counts, settings, `user.db` migration 2, GGUF reader, CLI engine selection and exit codes — needed by every story

**⚠️ CRITICAL**: No user story work starts until this phase is complete

### Tests (write first)

- [ ] T009 [P] Unit tests for letter counts, dominant script and `in_target_lang` in `crates/core/src/lang.rs`: pure zh/ru/en, mixed (Russian with Chinese words → ru), thresholds zh ≥ 70 % Han, ru ≥ 80 % Cyrillic, en ≥ 90 % Latin, text with no letters (research R9, R11)
- [ ] T010 [P] Settings tests in `crates/core/src/settings.rs`: defaults (config `model.idle_unload_secs` = 300, `model.threads` = 0, `model.context` = 0, `translate.target` = en, `explain.lang` = en, `model.active` absent), round trip, invalid language rejected (data-model.md §3 config model.active, model.catalog_url, model.idle_unload_secs, model.threads, model.context, translate.target, explain.lang)
- [ ] T011 [P] Migration 2 tests in `crates/core/tests/userdb.rs`: a 001 database (schema_version 1) upgrades to 2 with tables `models` and `ai_history` and index on `ai_history(created_at)`; 001 tables and rows untouched; fresh DB reaches version 2 (data-model.md §2)
- [ ] T012 [P] GGUF reader tests in `crates/core/tests/gguf.rs` with small synthetic GGUF files written by a test helper: reads `general.architecture`, `general.name`, block count, KV heads, key/value length, `n_ctx_train`, chat template presence; rejects bad magic, unsupported version, truncated header, tensor data beyond file size ("truncated") (research R10, data-model.md §2 Models.meta)
- [ ] T013 [P] `ScriptedEngine` tests in `crates/core/src/test_util.rs`: streams scripted chunks in order, honours per-chunk delay, returns `GenEnd::Cancelled` within one chunk after the `CancelFlag` is set, records received `GenRequest`s for assertions; the optional load phase reports progress steps and returns `Cancelled` when the flag is set during loading (research R13)

### Implementation

- [ ] T014 [P] Extend `crates/core/src/lang.rs`: `LetterCounts`, `dominant_lang(text) -> Option<Lang>` (most letters wins), `in_target_lang(text, lang) -> bool` with the R9 thresholds; keep `detect_script` behaviour for 001 callers
- [ ] T015 [P] Implement `crates/core/src/sysmem.rs`: `available_memory()`, `total_memory()`, `physical_cores()` via `sysinfo`; `default_threads()` = physical cores capped at 8; `DeviceClass` (`phone` on `target_os = "android"`, else `desktop`) with default context 4096/2048; only when core's `test-util` feature is on (enabled by the CLI's `dev-fixtures`), honour `OFFLINEGLOSS_DEBUG_AVAILABLE_MEM` (research R4, R5; contracts/cli.md testing hook)
- [ ] T016 [P] Add `[model]`, `[translate]`, `[explain]` sections to `Settings` in `crates/core/src/settings.rs` (data-model.md §3 config model.active, model.catalog_url, model.idle_unload_secs, model.threads, model.context, translate.target, explain.lang)
- [ ] T017 Implement core LLM types in `crates/core/src/llm/mod.rs`: `Role`, `ChatMessage`, `GenRequest` (incl. `grammar`, `json_schema`), `GenEnd`, `GenOutcome`, `ModelInfo`, `LlmEngine` trait (sync, `Send + Sync`), `LlmError` with `code()` (`model_needed`, `memory`, `data`, `cancelled`, …) and conversions from/to `CoreError`; reuse `crate::cancel::CancelFlag` (data-model.md §5 GenRequest, GenOutcome, LlmError)
- [ ] T018 Implement migration 2 in `crates/core/src/userdata/db.rs`: tables `models` (data-model.md §2 Models.id PK, Models.origin ∈ catalog|file, Models.path, Models.name, Models.version, Models.file_size, Models.sha256 NULL, Models.meta JSON, Models.installed_at RFC 3339) and `ai_history` (§2 AiHistory.id, AiHistory.kind ∈ translate|explain, AiHistory.input, AiHistory.context NULL, AiHistory.source_lang, AiHistory.target_lang, AiHistory.result, AiHistory.model_id, AiHistory.prompt_version, AiHistory.favorite DEFAULT 0, AiHistory.created_at RFC 3339 ms) + index on `created_at`
- [ ] T019 [P] Implement the GGUF header reader in `crates/core/src/llm/gguf.rs` (pure Rust, read-only, no full file load): `GgufInfo` with the fields of data-model.md §2 Models.meta (`arch`, `n_layer`, `n_layer_kv` per research R4 rules for qwen35/gemma4/unknown, `n_head_kv`, `key_length`, `value_length`, `n_ctx_train`, `has_chat_template`), `name`, `chat_template`, and `validate()` (supported arch list, chat template present, tensor data fits file)
- [ ] T020 Add `ScriptedEngine` and `ScriptedTurn` (chunks, delay, end) to `crates/core/src/test_util.rs`, loadable from a JSON script file (`ScriptedEngine::from_file`) for `OFFLINEGLOSS_TEST_ENGINE`, with an optional load phase (progress steps + delay per step, cancellable) so load progress and load cancellation are testable (research R13; FR-009)
- [ ] T021 Add exit codes 6 (`model_needed`) and 7 (`memory`) and 130 (`cancelled`) mapping for `LlmError` in `crates/cli/src/output.rs` (contracts/cli.md "Exit codes")
- [ ] T022 Implement engine selection in `crates/cli/src/engine.rs`: resolve model (`--model` > config `model.active`), open it via `offlinegloss-llama` when feature `local`, via `ScriptedEngine` when `dev-fixtures` and `OFFLINEGLOSS_TEST_ENGINE` is set, otherwise `LlmError::ModelNeeded` ("this build has no local model support"); shared clap args `--model`, `--force-load`, `--threads`; Ctrl-C handler that sets the `CancelFlag` and exits 130 on the second press (research R10; contracts/cli.md shared options)

**Checkpoint**: `cargo test --workspace` green; a scripted engine can be selected from the CLI

---

## Phase 3: User Story 1 — Translate text offline with a downloaded model (Priority: P1) 🎯 MVP

**Goal**: `model catalog` → `model install` → `translate` (argument, stdin, interactive) with streaming output, language detection, chunking and Ctrl-C, fully offline after install

**Independent Test**: In a temp data dir, install a model from a local test catalog (in-process HTTP server), then with no network `translate --to zh "Я читаю книгу в библиотеке."` streams the scripted Chinese output, stderr shows `ru → zh`, Ctrl-C mid-stream exits 130 within 1 s; with no model, exit 6 and `lookup` still works (spec US1 scenarios 1–9)

### Tests for User Story 1 (write first)

- [ ] T023 [P] [US1] Catalog tests in `crates/core/tests/model_catalog.rs`: built-in `models.json` parses and validates against `contracts/models-catalog.schema.json` rules; every URL is `https://huggingface.co/<repo>/resolve/<40-hex commit>/…`; at most one `default` per device class; `recommended` rule (device class ∈ `recommended_for` and `mem_required ≤ 0.6 × total RAM`); status `not_installed`/`partial`/`installed`/`update_available` (data-model.md §1 CatalogModel.id, CatalogModel.url, CatalogModel.sha256, CatalogModel.recommended_for, CatalogModel.mem_required, CatalogModel.default, CatalogModel.version)
- [ ] T024 [P] [US1] Registry + install tests in `crates/core/tests/model_registry.rs`: install from a `.part` verifies sha256, renames to `models/<id>.gguf`, inserts a `models` row with meta from the GGUF header; mismatch deletes `.part` and returns `Integrity`; first installed model becomes config `model.active`; `use` of unknown id → `NotFound`; status `ready`/`broken` (data-model.md §2 Models.id, Models.origin, Models.path, Models.sha256, Models.file_size, Models.meta; §6 "Model install")
- [ ] T025 [P] [US1] Translation prompt snapshots in `crates/core/src/llm/prompt.rs` (`insta`): six directions, multi-paragraph part, `PROMPT_VERSION` = 1 (research R5, R8)
- [ ] T026 [P] [US1] Translation service tests in `crates/core/tests/translate.rs` with `ScriptedEngine`: source detection and `--from` override; default target and fallback target when source equals default (contracts/cli.md `translate`); same source and given target → usage error; empty/whitespace → usage error and the engine is never called; > 10,000 chars → error naming the limit; chunking at blank lines into ≤ 1,000-token parts (600 on phone) and sentence split of an oversized paragraph; joined output keeps paragraph separators; `<think>…</think>` stripped; `max_tokens = 2 × input tokens + 64`; cancel mid-stream returns `cancelled: true` (data-model.md §5 TranslateRequest.text, TranslateRequest.from, TranslateRequest.to, Translation.parts, Translation.cancelled; research R11, R12)
- [ ] T027 [P] [US1] Model download test in `crates/remote/tests/download.rs` (reuse 001's Range server): `.gguf` download resumes from `.part` after interruption, sha256 checked; `models.json` fetch parses `generated_at` and is used only when newer than the built-in copy; a write error mid-download (simulated disk full) stops with a clear message and keeps the `.part` for resuming (research R6; spec edge case "Disk full")
- [ ] T028 [P] [US1] CLI tests in `crates/cli/tests/model.rs`: `model catalog` table columns `ID NAME SIZE MEMORY LANGS FOR LICENSE STATUS` with `★`, `--json` shape; `model install` from a local catalog with progress on stderr; Ctrl-C keeps `.part`, exit 130; `model list` and `model use` (contracts/cli.md `model`)
- [ ] T029 [P] [US1] CLI tests in `crates/cli/tests/translate.rs` (scripted engine via `dev-fixtures` + `OFFLINEGLOSS_TEST_ENGINE`): argument, stdin, `-i` with two lines and `:to`/`:from`/`:quit`; stdout holds only the translation; stderr header `ru → zh · <model>`; `--json` object fields `text, from, to, detected, model, parts, ms`; exit 2 cases; no model → exit 6 with install hint and `lookup` still exit 0; Ctrl-C (SIGINT to child) during a slow script stops output within 1 s, `[cancelled]` on stderr, exit 130 (SC-003); a second SIGINT while stopping exits 130 at once (spec edge case "Ctrl-C pressed twice")
- [ ] T030 [P] [US1] Template tests in `crates/llama/src/template.rs`: render recorded Gemma 4 and Qwen3.5 chat templates (fixture strings from the spike) with system + user + assistant + user turns, `add_generation_prompt = true`, `enable_thinking = false`; expected prefixes `<bos><|turn>system` and `<|im_start>system`; render failure falls back (research R7)

### Implementation for User Story 1

- [ ] T031 [P] [US1] Write the built-in catalog `crates/core/src/llm/models.json` with the three pinned models from research R6, `default` on `gemma-4-e2b-q4km` (desktop) and `qwen3.5-2b-q4km` (phone) (data-model.md §1 CatalogModel.id, CatalogModel.name, CatalogModel.family, CatalogModel.params_b, CatalogModel.version, CatalogModel.file_size, CatalogModel.sha256, CatalogModel.url, CatalogModel.mem_required, CatalogModel.recommended_for, CatalogModel.langs, CatalogModel.license, CatalogModel.attribution, CatalogModel.source_url, CatalogModel.default)
- [ ] T032 [US1] Implement `crates/core/src/llm/catalog.rs`: `ModelCatalog`/`CatalogModel` types, `builtin()` (`include_str!`), `validate()` (id pattern, https/loopback URL, sha256 hex, commit-pinned HF URL), cache in `<data>/models.cache.json` choosing the newer `generated_at`, `recommended(device_class, total_ram)`, `status()`; reuse helpers from `dict/catalog.rs` where they fit (data-model.md §1 CatalogModel.id, CatalogModel.name, CatalogModel.version, CatalogModel.langs, CatalogModel.license, CatalogModel.attribution, CatalogModel.source_url, CatalogModel.url, CatalogModel.file_size, CatalogModel.sha256, CatalogModel.mem_required, CatalogModel.recommended_for, CatalogModel.default; research R6)
- [ ] T033 [US1] Implement `crates/core/src/llm/registry.rs` (catalog part): `list()` with computed status `ready`/`broken`/`update_available`, `get()`, `active()`/`set_active()` (config `model.active`; an active id that is not installed → none), `register_catalog()`; `paths` gain `models/` and `models/.partial/` (data-model.md §2 Models.id, Models.origin, Models.path, Models.name, Models.version, Models.file_size, Models.sha256, Models.meta, Models.installed_at; §3 config model.active)
- [ ] T034 [US1] Implement `crates/core/src/llm/install.rs`: sha256 of `.part` (reuse `dict::install::sha256_file`) → GGUF header check → atomic rename to `models/<id>.gguf` → row; replacing an update removes the old file only after success; first model becomes active (data-model.md §6 "Model install")
- [ ] T035 [P] [US1] Generalize `crates/remote/src/catalog_fetch.rs` over the catalog type and add the `models.json` fetch (`models-latest` release URL or config `model.catalog_url`); model files use the existing `download.rs` (research R6)
- [ ] T036 [P] [US1] Implement the translation prompt in `crates/core/src/llm/prompt.rs`: `PROMPT_VERSION = 1`, system instruction (only the translation, keep paragraph breaks, no quotes/notes), user message with source/target language names (research R5)
- [ ] T037 [US1] Implement `crates/core/src/llm/translate.rs`: target/source resolution rules, input limits, token estimate, paragraph/sentence chunking (R12), `<think>` stripping, per-part `max_tokens`, sampling temp 0.2 / top-p 0.9 (R5) (data-model.md §5 TranslateRequest.text, TranslateRequest.from, TranslateRequest.to, Translation.text, Translation.from, Translation.to, Translation.parts, Translation.cancelled)
- [ ] T038 [US1] Implement `translate()` in `crates/core/src/llm/service.rs` over `&dyn LlmEngine`: streams each part's text to a callback, joins with the original separators, stops at cancel (data-model.md §5 Translation.model_id)
- [ ] T039 [US1] Implement `crates/llama/src/template.rs`: render the GGUF chat template with minijinja + minijinja-contrib (`pycompat`, `loop_controls`, `raise_exception`, `strftime_now`), `add_generation_prompt = true`, `enable_thinking = false`; fall back to llama.cpp's built-in matcher on error (research R7)
- [ ] T040 [US1] Implement `LlamaEngine` in `crates/llama/src/engine.rs`: `load(path, threads, n_ctx, progress, cancel)` (progress callback returns `false` on cancel → `Cancelled`, memory freed); `generate()` decodes the prompt in ≤ 128-token batches with cancel checks, samples with temp/top-p or grammar, checks the flag every token, reports ttft and token count, detokenizes UTF-8 safely across token boundaries (research R1, R5, R10); `ModelInfo` from GGUF metadata
- [ ] T041 [US1] Implement CLI `model catalog [--refresh]`, `model install <ID>...`, `model list`, `model use <ID>` in `crates/cli/src/cmd/model.rs` (progress bar, resume, sha256, Ctrl-C exit 130 keeps `.part`, JSON shapes as `dict install`; offline refresh → cached/built-in with a note, exit 0) (contracts/cli.md `model`)
- [ ] T042 [US1] Implement CLI `translate` in `crates/cli/src/cmd/translate.rs`: TEXT / stdin / `-i` session (`:to`, `:from`, `:quit`), generation on a dedicated thread, streaming to stdout, header and load progress on stderr, `[cancelled]` + exit 130, `--json`, exit 2/6 rules (contracts/cli.md `translate`)
- [ ] T043 [US1] Offline test in `crates/cli/tests/offline_llm.rs`: start a local TCP listener that records every accepted connection, point `HTTP_PROXY`/`HTTPS_PROXY`/`ALL_PROXY` and config `model.catalog_url` at it, run `translate` (scripted engine), assert success and zero connections; the `unshare -rn` check stays a manual step in T081; same check in the later stories' tests extends this file (FR-024, SC-007)

**Checkpoint**: Story 1 works end-to-end with the scripted engine in CI; manually with a real model per quickstart.md §2–3

---

## Phase 4: User Story 2 — Understand a word in context (Priority: P2)

**Goal**: `explain WORD [--context] [--lang]` prints dictionary entries first, then a grammar-constrained structured explanation, with retry and unstructured fallback

**Independent Test**: With fixture `ru_en` dictionary and a scripted engine returning recorded spike outputs, `explain книгами --context "Он пришёл с книгами." --lang en` prints the `книга` entry first, then an explanation with lemma `книга`; recorded broken outputs produce retry then `(unstructured answer)` (spec US2 scenarios 1–8)

### Tests for User Story 2 (write first)

- [ ] T044 [P] [US2] Grammar snapshots in `crates/core/src/llm/grammar.rs` (`insta`): GBNF with fixed key order and limits (senses 1–4, examples 0–2, strings ≤ 200 chars, notes ≤ 300) and the equivalent JSON Schema export (research R8; data-model.md §5 StructuredExplanation.lemma, StructuredExplanation.pos, StructuredExplanation.senses, StructuredExplanation.examples, StructuredExplanation.notes)
- [ ] T045 [P] [US2] Explanation prompt snapshots in `crates/core/src/llm/prompt.rs`: with/without context, with dictionary reference (top 3 hits, senses truncated to ~600 chars), with resolved base form, no dictionary hit, each explanation language; one-shot example turn present (research R8)
- [ ] T046 [P] [US2] Parser fixtures in `crates/core/tests/fixtures/explain/` recorded from the spike (valid Gemma 4 E2B outputs; Qwen3.5 4B JSON fragments in senses; inflected lemma; `", {"` senses; truncated JSON; non-JSON text) and tests in `crates/core/tests/explain.rs`: valid → `Structured`; empty optional strings → `None`; missing lemma/pos/senses or invalid senses → invalid; dictionary-resolved lemma overrides the model's; invalid → one greedy retry → `Unstructured` with readable fields joined or raw text (FR-019, FR-020; data-model.md §5 StructuredExplanation.lemma, StructuredExplanation.pos, StructuredExplanation.pronunciation, StructuredExplanation.meaning_in_context, StructuredExplanation.senses, StructuredExplanation.examples, StructuredExplanation.notes, ExplanationBody.Unstructured)
- [ ] T047 [P] [US2] CLI tests in `crates/cli/tests/explain.rs` (scripted engine + fixture dictionaries): dictionary block printed before the rule `── AI explanation (<model>) ──`; human layout; `--json` shape incl. `backed_by_dictionary`; `zzyzx` → `Not in installed dictionaries.` + `(not backed by a dictionary)`; no model → entries + hint on stderr, exit 6; Ctrl-C stops within 1 s, exit 130 (contracts/cli.md `explain`)

### Implementation for User Story 2

- [ ] T048 [P] [US2] Implement `crates/core/src/llm/grammar.rs`: GBNF generator for the explanation schema and `json_schema()` export (research R8)
- [ ] T049 [P] [US2] Implement the explanation prompt in `crates/core/src/llm/prompt.rs`: system instructions, one worked example turn, request with word, language, context, explanation language, dictionary reference and base form (research R8; data-model.md §5 ExplainRequest.word, ExplainRequest.context, ExplainRequest.lang, ExplainRequest.from)
- [ ] T050 [US2] Implement `crates/core/src/llm/explain.rs`: parse + validate, empty → `None`, lemma rule, unstructured rendering (data-model.md §5 Explanation.dictionary, Explanation.backed_by_dictionary, ExplanationBody, StructuredExplanation.lemma, StructuredExplanation.pos, StructuredExplanation.senses, StructuredExplanation.pronunciation, StructuredExplanation.meaning_in_context, StructuredExplanation.examples, StructuredExplanation.notes, Example.source, Example.translation)
- [ ] T051 [US2] Implement `explain()` in `crates/core/src/llm/service.rs`: 001 lookup (top 3 hits) returned first via callback, generation with grammar, temp 0.2, `max_tokens` 400, one greedy retry, fallback; cancellation (data-model.md §6 "Explanation")
- [ ] T052 [US2] Implement CLI `explain` in `crates/cli/src/cmd/explain.rs`: print dictionary hits in 001 format immediately, spinner on stderr while generating, structured/unstructured rendering, `--json`, exit 6 after printing entries when no model (contracts/cli.md `explain`)
- [ ] T053 [US2] Extend `crates/cli/tests/offline_llm.rs` with `explain` (FR-024)

**Checkpoint**: Stories 1 and 2 pass independently; quickstart.md §4 with a real model

---

## Phase 5: User Story 3 — Manage models and memory (Priority: P2)

**Goal**: memory check before every load (warn/refuse/override), import of local GGUF files, remove, info, broken/update status, load cancellation UI, idle and on-demand unload in interactive mode

**Independent Test**: Import a synthetic GGUF, make it active, translate (scripted), then with `OFFLINEGLOSS_DEBUG_AVAILABLE_MEM` below the estimate loading is refused with exit 7 and `--force-load` proceeds; remove the model and the file is gone (spec US3 scenarios 1–9)

### Tests for User Story 3 (write first)

- [ ] T054 [P] [US3] Memory estimate tests in `crates/core/tests/memory.rs`: catalog model uses `mem_required`; imported model uses `file_size + kv_bytes(n_ctx) + max(0.7 × file_size, 512 MiB)` with `n_layer_kv` rules; thresholds load ≤ 0.85 × available, warn up to 1.0 ×, refuse above; across simulated memory levels loading is never attempted when refused (SC-006) (data-model.md §4; §1 CatalogModel.mem_required; §2 Models.file_size, Models.meta)
- [ ] T055 [P] [US3] Import/remove tests in `crates/core/tests/model_registry.rs`: import registers by absolute path with `file-<slug>` id, `origin = file`, version `file-<mtime date>`, file not modified (mtime + hash unchanged); truncated/bad-magic/no-template file rejected with reason and nothing added; existing id → `Conflict` unless replace; remove deletes catalog file but only unregisters imported ones and clears config `model.active`; missing/resized file → `broken`; catalog version change → `update_available` (data-model.md §2 Models.id, Models.origin, Models.path, Models.version, Models.file_size; §3 config model.active)
- [ ] T056 [P] [US3] CLI tests in `crates/cli/tests/model.rs`: `model import` (+ `--id`, `--name`, `--replace`), `model remove` (TTY prompt vs `--yes`, exit 2 without it), `model info` shows estimate and available memory, `model list` columns `ID NAME SIZE MEMORY ORIGIN STATUS ACTIVE` and JSON fields; `OFFLINEGLOSS_DEBUG_AVAILABLE_MEM` → exit 7 with needed/available and smaller-model hint, `--force-load` proceeds; broken active model → clear error, `lookup` still works; with a scripted load phase, load progress shows on stderr and SIGINT during loading exits 130 promptly (US3 scenario 6, FR-009) (contracts/cli.md `model`, exit code 7)
- [ ] T057 [P] [US3] Interactive unload tests in `crates/cli/tests/translate.rs`: with config `model.idle_unload_secs` = 1, a request after the idle period shows load progress again; `:unload` frees and the next line reloads (data-model.md §3 config model.idle_unload_secs; §6 "Model lifecycle")

### Implementation for User Story 3

- [ ] T058 [P] [US3] Implement `crates/core/src/llm/memory.rs`: `estimate(model, n_ctx)` and `check(need, available) -> Fit::{Ok, Warn, Refuse}` with message data `{need, available}` (data-model.md §4; research R4)
- [ ] T059 [US3] Add import, remove and update detection to `crates/core/src/llm/registry.rs` (desktop only: import returns a usage error on Android) using `gguf::validate` (data-model.md §2 Models.*; FR-005)
- [ ] T060 [US3] Wire the memory check into `crates/cli/src/engine.rs` before every load: Ok → load; Warn → warning on stderr (ask on an interactive TTY); Refuse → exit 7 unless `--force-load`, which prints the estimate first; load progress bar on stderr cancellable with Ctrl-C (exit 130) (FR-008, FR-009)
- [ ] T061 [US3] Implement CLI `model import`, `model remove`, `model info` in `crates/cli/src/cmd/model.rs` (contracts/cli.md `model`)
- [ ] T062 [US3] Add idle unload and `:unload` to the interactive session in `crates/cli/src/cmd/translate.rs`: engine kept in an `Option`, dropped after config `model.idle_unload_secs` without a request, reloaded on the next one (research R10; FR-010)

**Checkpoint**: Stories 1–3 pass independently; quickstart.md §5

---

## Phase 6: User Story 4 — Compare models and prompts with an evaluation report (Priority: P3)

**Goal**: `eval [--out] [--only] [--limit]` runs the versioned eval set v1 and writes a comparable Markdown + JSONL report

**Independent Test**: With a scripted engine, `eval --limit 2` writes `<data>/eval/<timestamp>-<model>.md` and `.jsonl` with the header fields, per-item rows (input, output, ttft, total, tokens/s, `in_target_lang`, `structured`, `matches_dictionary`, empty `rating`) and the per-direction summary; Ctrl-C writes a report marked incomplete (spec US4 scenarios 1–4)

### Tests for User Story 4 (write first)

- [ ] T063 [P] [US4] Eval set tests in `crates/core/tests/eval.rs`: `eval_v1.json` parses; 90 source sentences (30 per language, 6 multi-paragraph) → 180 items, 30 per direction; 30 words, 10 per language, each with context; stable order; `--limit N` takes the first N per direction/language (research R9)
- [ ] T064 [P] [US4] Eval runner/report tests in `crates/core/tests/eval.rs` with `ScriptedEngine`: header (model id/name/version/sha256, `eval set v1`, `prompt version 1`, threads, context, device class, date); per-item checks; summary medians; partial and incomplete markers; two runs list the same items in the same order (FR-026, FR-027; insta snapshot of the Markdown with timings redacted)
- [ ] T065 [P] [US4] CLI tests in `crates/cli/tests/eval.rs`: `--out`, `--only translate|explain`, `--limit`, progress on stderr, summary on stdout, Ctrl-C → report for done items, exit 130 (contracts/cli.md `eval`)

### Implementation for User Story 4

- [ ] T066 [P] [US4] Write the eval set `crates/core/src/llm/eval_v1.json` (90 sentences zh/en/ru, everyday to news register, 6 multi-paragraph; 30 words incl. nouns, verbs, adjectives, an idiom, inflected forms such as `книгами`, each with a context sentence) (research R9)
- [ ] T067 [US4] Implement `crates/core/src/llm/eval.rs`: load set, iterate via `service::translate`/`service::explain`, collect timings and checks (`in_target_lang`, `structured`, `matches_dictionary`), write `.jsonl` incrementally and the Markdown report with header, per-item table with `rating` column, summaries; stop after the current item on cancel (research R9)
- [ ] T068 [US4] Implement CLI `eval` in `crates/cli/src/cmd/eval.rs` (default out `<data>/eval/`) (contracts/cli.md `eval`)
- [ ] T069 [US4] Extend `crates/cli/tests/offline_llm.rs` with `eval --limit 1` (SC-007)

**Checkpoint**: all four stories pass independently; quickstart.md §6 with a real model

---

## Phase 7: AI history and favorites (FR-025, cross-story)

**Purpose**: save completed translations and explanations in history, markable as favorites; touches US1 and US2 commands, so it comes after them

- [ ] T070 [P] Tests in `crates/core/tests/ai_history.rs`: record translate/explain rows; cancelled results not recorded; `history.enabled = false` and `--no-history` skip recording; merged list by time with lookups; delete by id; clear clears both; favorite flag toggles (data-model.md §2 AiHistory.kind, AiHistory.input, AiHistory.context, AiHistory.source_lang, AiHistory.target_lang, AiHistory.result, AiHistory.model_id, AiHistory.prompt_version, AiHistory.favorite, AiHistory.created_at)
- [ ] T071 [P] CLI tests in `crates/cli/tests/history.rs`: `history list --kind`, `history show <ID>`, `history delete --id`, `history clear`, `fav add/remove --id`, `fav list` with both kinds; 001 JSON fields unchanged, only additive `kind`, `id`, `source_lang`, `target_lang`, `result`, `model` (contracts/cli.md "History & favorites")
- [ ] T072 Implement `crates/core/src/userdata/ai_history.rs`: `record`, `list`, `get`, `delete`, `clear`, `set_favorite`, and merged listing with `userdata::history` (data-model.md §2 AiHistory.*; explain results stored as JSON of `Explanation`)
- [ ] T073 Record completed results from `crates/cli/src/cmd/translate.rs` and `crates/cli/src/cmd/explain.rs` (not cancelled ones; respect `--no-history` and `history.enabled`)
- [ ] T074 Extend `crates/cli/src/cmd/history.rs` and `crates/cli/src/cmd/fav.rs` with the new options and merged output

**Checkpoint**: `cargo test --workspace` green; 001 history/fav tests unchanged and passing

---

## Phase 8: Polish & Cross-Cutting Concerns

- [ ] T075 [P] Turn `.github/workflows/llm-smoke.yml` into the real-model smoke job: `workflow_dispatch` + weekly schedule, non-blocking, on `ubuntu-latest` and `macos-latest`: build the CLI with `local`, `model import` Qwen3.5 0.8B (downloaded from its pinned URL), run `eval --limit 2`, assert structure only (report exists, all items have output, JSON valid) (research R13; constitution V)
- [ ] T076 [P] Update `docs/cli.md` with `translate`, `explain`, `model`, `eval` and history/fav changes from contracts/cli.md
- [ ] T077 [P] Update `README.md`: build needs `cmake` + C++ compiler, `local` feature, model catalog and licenses/attribution, privacy note (no network during translate/explain/eval)
- [ ] T078 Publish `models.json` as an asset of release `models-latest`, the same way 001 publishes the dictionary catalog, matching the built-in copy (research R6)
- [ ] T079 Run the full eval (`offlinegloss eval`) with `gemma-4-e2b-q4km`, `qwen3.5-4b-q4km` and `qwen3.5-2b-q4km`; check SC-004 (≥ 95 % target language per direction) and SC-005 (≥ 90 % structured, and review by hand every structured word with `matches_dictionary = false` to confirm none contradicts the dictionary's first sense); confirm or change the catalog `default` flags in `crates/core/src/llm/models.json` and record the results in `specs/002-local-llm/research.md` R2 (plan.md Implementation Notes)
- [ ] T080 Manual (bilingual reviewer): fill the `rating` column for the 30-sentence sample per direction of the default desktop model's report and record the rate (≥ 80 % per direction, SC-004) in `specs/002-local-llm/research.md` R2
- [ ] T081 Run quickstart.md §1–8 end-to-end (incl. `unshare -rn` offline check and the Android emulator check in §8) and fix what fails
- [ ] T082 Delete `spikes/llm/` and the `macos-spike` job, and remove references to it in `specs/002-local-llm/research.md` and plan.md (plan.md Complexity Tracking)
- [ ] T083 Mark feature 002 done in `docs/roadmap.md`

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: T001→T002 is the macOS go/no-go; it may run in parallel with everything else but must pass before Story 1 is merged. T003→T004–T007→T008
- **Foundational (Phase 2)**: depends on Setup; blocks all stories
- **US1 (Phase 3)**: depends on Foundational. MVP
- **US2 (Phase 4)**: depends on Foundational and on US1's model management (T032–T034, T041) and `LlamaEngine` (T039–T040); not on translation itself
- **US3 (Phase 5)**: depends on Foundational and US1's registry (T033) and engine selection; T062 extends US1's interactive session (T042)
- **US4 (Phase 6)**: depends on US1 (`service::translate`) and US2 (`service::explain`)
- **AI history (Phase 7)**: depends on US1 and US2 commands
- **Polish (Phase 8)**: after all stories; T079/T080 need real models

### Within Each Story

Tests first (must fail) → core logic → llama/remote → CLI commands → checkpoint run.

### Parallel Opportunities

- Phase 1: T004–T007 in parallel after T003; T001/T002 independent of all of them
- Phase 2: tests T009–T013 in parallel; T014–T016 and T019 in parallel; T017→T020→T022
- US1: tests T023–T030 in parallel; T031, T035, T036 in parallel; core (T032–T034, T037–T038) parallel with llama (T039–T040)
- US2: T044–T047 in parallel; T048 and T049 in parallel
- US3: T054–T057 in parallel; T058 parallel with T059
- US4: T063–T065 in parallel; T066 (writing the eval set) can start any time after Phase 2
- Phase 8: T075–T078 in parallel

## Parallel Example: User Story 1

```bash
# Tests together:
Task: "Catalog tests in crates/core/tests/model_catalog.rs"
Task: "Registry + install tests in crates/core/tests/model_registry.rs"
Task: "Translation service tests in crates/core/tests/translate.rs"
Task: "Template tests in crates/llama/src/template.rs"
# Independent implementation streams:
Task: "Built-in catalog crates/core/src/llm/models.json"
Task: "Translation prompt in crates/core/src/llm/prompt.rs"
Task: "LlamaEngine in crates/llama/src/engine.rs"
```

## Implementation Strategy

### MVP First (User Story 1)

1. Phase 1 Setup (start the macOS job T001/T002 first) → Phase 2 Foundational
2. Phase 3 US1 → **STOP and validate**: CI green with the scripted engine; quickstart.md §2–3 with a real model
3. Commit / PR checkpoint

### Incremental Delivery

1. + US2 → word explanations (quickstart §4)
2. + US3 → memory protection, import, remove, idle unload (§5)
3. + US4 → evaluation reports (§6)
4. + AI history → FR-025
5. Polish → defaults confirmed by the full eval, smoke job, docs, spike removed

## Notes

- Commit after each task or logical group; one PR for the feature branch `002-local-llm`
- No CI test may use a real model or the internet (constitution V); real models only in `llm-smoke.yml` and manual quickstart runs
- Keep `offlinegloss-core` free of llama.cpp and HTTP (constitution II) — enforce in review
- `unsafe_code = "forbid"` stays: the spike needed no `unsafe`
