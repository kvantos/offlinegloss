# Implementation Plan: Local AI Translation and Word Explanation

**Branch**: `002-local-llm` | **Date**: 2026-12-07 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/002-local-llm/spec.md`

## Summary

Add offline sentence translation and dictionary-grounded word explanation to the
`offlinegloss` CLI, using a local GGUF model run by llama.cpp (`llama-cpp-2`) in a new crate
`offlinegloss-llama`. Everything model-independent (prompts, grammar, parsing, chunking, memory
check, model catalog and registry, eval set, history) lives in `offlinegloss-core` behind a sync
`LlmEngine` trait, so it is tested with a scripted engine and reused by the server in 003.
Models come from a built-in, commit-pinned catalog that downloads directly from the publishers'
Hugging Face repositories (resumable, sha256-verified, reusing 001's downloader), or are
imported from a local file on desktop. The spike chose **Gemma 4 E2B** as the desktop default
(first token 1.0 s, best quality) and **Qwen3.5 2B** as the phone default (1.4 GB peak on
Android) ([research.md](research.md) R2, R3). Explanations use a GBNF grammar plus validation,
retry and an unstructured fallback (R8).

## Technical Context

**Language/Version**: Rust stable, edition 2024, MSRV 1.85 (unchanged)

**Primary Dependencies**: new: `llama-cpp-2 =0.1.161` (`default-features = false`,
features `common`; + `metal` on macOS, `android-static-stdcxx` on Android), `minijinja` 3.1
(`loop_controls`) + `minijinja-contrib` 3.1 (`pycompat`) in `offlinegloss-llama`; `sysinfo`
(memory + physical cores) in core. Reused from 001: `rusqlite`, `serde_json`, `toml`, `sha2`,
`reqwest`/`tokio` (remote), `clap`, `indicatif`, `insta`, `assert_cmd`, `axum` (test server).
Build dependency: `cmake` + C++ compiler for llama.cpp.

**Storage**: `user.db` migration 2 (`models`, `ai_history`); model files in `<data>/models/`;
`models.cache.json`; eval reports in `<data>/eval/`; `config.toml` additions
([data-model.md](data-model.md))

**Testing**: `cargo test` with `ScriptedEngine`, prompt/grammar snapshots, parser fixtures
recorded from the spike, local HTTP server for downloads; non-blocking real-model smoke job
(Qwen3.5 0.8B, Linux + macOS) (R13)

**Target Platform**: Linux and macOS (CLI); `offlinegloss-llama` must also build for
`aarch64-linux-android` (CI) so 005 is not blocked

**Project Type**: Rust workspace: libraries (core, llama, remote) + CLI

**Performance Goals**: SC-002: first token ≤ 2 s warm, ≤ 15 s including load (spike: 1.0 s /
2.5 s with Gemma 4 E2B on a 2018 4-core laptop); SC-003: cancel ≤ 1 s

**Constraints**: no network during translate/explain/eval (FR-024); refuse loads that do not
fit memory (FR-008, R4); every long operation cancellable; models never bundled; core free of
inference/HTTP/UI deps

**Scale/Scope**: 3 catalog models (1.3–3.1 GB); inputs up to 10,000 characters; eval set v1 =
180 translation items + 30 words; single local user

All unknowns resolved in [research.md](research.md) (R1–R13), except the **macOS
measurement**, which is the first task of `/speckit-tasks` (research "Go / no-go").

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-checked after Phase 1 design.*

| Principle | Check | Result |
|---|---|---|
| I. Privacy & Offline First | translate/explain/eval make no network calls (FR-024, tested with network disabled, SC-007); only `model catalog --refresh` / `model install` use the network; models never bundled; catalog downloads sha256-verified and pinned to a commit | PASS |
| II. UI-Independent Core | `LlmEngine`, prompts, grammar, parsing, chunking, memory check, catalog in core with no llama.cpp/HTTP/UI deps; llama.cpp only in `offlinegloss-llama`; every capability is a CLI command first; `sysinfo` in core is OS memory info, not UI/HTTP/inference | PASS |
| III. Graceful Degradation & Low Memory | lazy load with progress and cancel; memory check refuses/warns before load (R4); idle unload in interactive mode; no model → translate says so (exit 6), explain still shows dictionary; all 001 commands unchanged; Ctrl-C stops generation within one token / one 128-token prompt batch | PASS |
| IV. Server Contract | no server in this feature; result types and JSON shapes ([contracts/cli.md](contracts/cli.md)) are designed to become API v1 wire types in 003 | N/A (prepared) |
| V. Deterministic Testing | CI uses `ScriptedEngine`, snapshots and recorded fixtures only; real models only in a non-blocking smoke job asserting structure | PASS |
| VI. Simplicity | one new crate (`llama`, listed in the constitution); no partial-JSON streaming; no per-model prompt quirks; no re-hosting of models; three new deps justified below | PASS (justified) |

**Post-design re-check (after Phase 1)**: PASS. The design adds no services or protocols. The
data model adds two tables to the existing `user.db` and no new file formats (models stay
upstream GGUF files). The dead session's `chat` catalog field was removed as unneeded (R7).

## Project Structure

### Documentation (this feature)

```text
specs/002-local-llm/
├── plan.md              # this file
├── research.md          # Phase 0 (spike results, model choice)
├── data-model.md        # Phase 1
├── quickstart.md        # Phase 1
├── contracts/
│   ├── cli.md                       # translate / explain / model / eval / history changes
│   └── models-catalog.schema.json   # models.json format 1
├── checklists/requirements.md
└── tasks.md             # /speckit-tasks (not created here)
```

### Source Code (repository root)

```text
Cargo.toml                    # + members crates/llama; + workspace deps llama-cpp-2, minijinja(-contrib), sysinfo
.github/workflows/ci.yml      # + cmake for llama builds; + cargo-ndk build of offlinegloss-llama (arm64)
.github/workflows/llm-smoke.yml   # new, non-blocking: real model (Qwen3.5 0.8B) on linux + macos-latest; macOS go/no-go

crates/core/src/
├── lang.rs                   # + letter counts, dominant script, in_target_lang (R9, R11)
├── settings.rs               # + [model], [translate], [explain] sections
├── sysmem.rs                 # available/total memory, physical cores (sysinfo)
├── llm/
│   ├── mod.rs                # LlmEngine trait, ChatMessage, GenRequest, GenOutcome, LlmError
│   ├── gguf.rs               # GGUF header reader: arch, attention sizes, chat template, size check
│   ├── memory.rs             # estimate + check thresholds (R4)
│   ├── catalog.rs            # models.json types, built-in copy, cache, status
│   ├── models.json           # built-in catalog (include_str!)
│   ├── registry.rs           # installed models (user.db `models`), active model, import, remove
│   ├── install.rs            # verify sha256 → atomic rename → register
│   ├── prompt.rs             # PROMPT_VERSION, translation + explanation prompts
│   ├── grammar.rs            # GBNF from explanation schema (+ JSON Schema export)
│   ├── explain.rs            # parse, validate, lemma rule, retry, unstructured fallback (R8)
│   ├── translate.rs          # language resolution, chunking (R12), streaming join
│   ├── service.rs            # orchestration over &dyn LlmEngine
│   ├── eval.rs               # eval runner + report (md + jsonl)
│   └── eval_v1.json          # eval set v1 (R9)
├── userdata/
│   ├── db.rs                 # + migration 2
│   └── ai_history.rs         # translations/explanations history + favorite flag
└── test_util.rs              # + ScriptedEngine
crates/core/tests/{gguf, model_catalog, model_registry, translate, explain, memory, eval, ai_history}.rs

crates/llama/                 # offlinegloss-llama (new)
└── src/{lib.rs, engine.rs, template.rs}   # LlamaEngine: load (progress/cancel), minijinja template, generate loop

crates/remote/src/
└── catalog_fetch.rs          # + models.json fetch (generic over catalog type)

crates/cli/src/
├── main.rs                   # + feature `local` (default) → offlinegloss-llama
├── engine.rs                 # engine selection: llama / scripted (dev-fixtures) / none; load progress UI
└── cmd/{translate.rs, explain.rs, model.rs, eval.rs, history.rs*, fav.rs*}   (* = changed)
crates/cli/tests/{translate.rs, explain.rs, model.rs, eval.rs, offline_llm.rs}

docs/cli.md                   # + new commands
README.md                     # + models, build needs cmake
spikes/llm/                   # spike, deleted at the end of the feature
```

**Structure Decision**: the workspace keeps the constitution's layout; this feature adds
`crates/llama`. Model download reuses `offlinegloss-remote`'s downloader; model catalog types
follow the dictionary catalog pattern in core.

## Implementation Notes (for /speckit-tasks)

- Order: macOS spike job (go/no-go) → core `llm` types + `ScriptedEngine` → catalog/registry/
  install + `model` commands → `offlinegloss-llama` engine → `translate` (Story 1 MVP) →
  `explain` (Story 2) → memory check, import, idle unload (Story 3) → `eval` (Story 4) →
  history/favorites → docs, CI android build, delete `spikes/`.
- Story 1 includes the parts of model management it needs (catalog, install, use); Story 3
  adds import, remove, memory refusal UI, interactive idle unload.
- Prompt decode in 128-token batches with cancel checks; generation checks the flag every token.
- Explanation output is not streamed; translation is.
- `history list` merges `history` and `ai_history` by time without changing 001 JSON fields
  (only additive `kind`, `id`).
- The re-evaluation of the defaults with the full eval set (R2) happens before the catalog's
  `default` flags are final.

## Complexity Tracking

| Violation / addition | Why Needed | Simpler Alternative Rejected Because |
|-----------|------------|-------------------------------------|
| New crate `offlinegloss-llama` (listed in constitution) | keeps llama.cpp (C++ build, cmake) out of core and out of builds without `local` | putting it in CLI would make core tests and the 003 server depend on CLI code |
| Dependency `minijinja` + `minijinja-contrib` | render each model's own chat template; Gemma 4 fails with llama.cpp's built-in matcher (R7) | hard-coded templates break with each new model family and for imported models |
| Dependency `sysinfo` (core) | available memory and physical cores on Linux, macOS, Android (R4, R5) | hand-written `/proc/meminfo` + macOS `vm_stat`/mach code means two parsers or `unsafe` |
| Build dependency `cmake` | required by llama.cpp's build | none: constitution mandates llama.cpp |
| Temporary `spikes/llm/` (outside workspace) | reproducible measurements behind research.md | deleted when the feature merges |
