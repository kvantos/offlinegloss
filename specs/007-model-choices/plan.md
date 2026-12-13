# Implementation Plan: More Model Choices — Larger Models and Dedicated Translation Models

**Branch**: `007-model-choices` | **Date**: 2026-12-10 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/007-model-choices/spec.md`

## Summary

Widen the model catalog of feature 002 in two directions, with no new crate, dependency or
runtime:

1. **Larger general models** for desktops and Macs with more memory, chosen by the full eval
   ([research.md](research.md) R2). The catalog shows a size tier, whether each model suits
   this machine (a stricter rule derived from the load-time memory check, R3) and an expected
   speed for this machine class, taken from eval measurements on reference machines (R4).
2. **Dedicated translation models**: MADLAD-400 3B, a T5 encoder-decoder, runs through the
   existing `llama-cpp-2` engine via its encoder API. The spike translated the full eval set
   (R1). A new `translate.model` setting selects the translation model separately from the
   general model, and explanations always use a general model (R5).
3. **Language rules**: `model.by_language` assigns an installed model to a language (e.g.
   Chinese → Qwen3.5 4B); translations and explanations involving that language use it
   automatically, also within an interactive session (R5, Story 4). Catalog models can carry a
   one-line quality note (MADLAD-400: weaker for Russian/Chinese; Qwen3.5 4B: strong for Chinese).
4. **Evaluation comparison**: eval writes a summary JSON per run, and `eval compare` puts
   several runs side by side. Translation-only models run translation items only (R8).

The catalog moves to **format 2** (`models-v2.json`), because 002 binaries reject unknown
fields. `models.json` (format 1) stays published for them (R9).

## Technical Context

**Language/Version**: Rust stable, edition 2024, MSRV 1.85 (unchanged)

**Primary Dependencies**: none new. `llama-cpp-2 =0.1.161` already exposes `encode`,
`decode_start_token` and the T5 architecture (R1). Everything else is reused from 001/002.

**Storage**: no schema migration. Model kind and prompt format go into the existing `models.meta`
JSON column. New: `translate.model` in `config.toml`, `<stem>.summary.json` next to eval
reports, and the built-in catalog `models-v2.json` ([data-model.md](data-model.md))

**Testing**: `cargo test` with `ScriptedEngine` (+ `Seq2Seq` rules), catalog v1/v2 fixtures,
simulated total memory (`OFFLINEGLOSS_DEBUG_TOTAL_MEM`, dev-fixtures only, like 002's
available-memory hook) for tiers and suitability. Real models only in manual quickstart runs
and the non-blocking smoke job (constitution V).

**Target Platform**: Linux and macOS desktop (CLI). Android keeps 002 behavior: the larger tiers
are desktop-only, and MADLAD-400 is not offered on phones in this feature (R6).

**Project Type**: Rust workspace: libraries (core, llama, remote) + CLI

**Performance Goals**: translation model ≤ 2 s to first words once loaded (SC-004; spike:
0.35 s); speed figures in the catalog within 2× of measured (SC-003); defaults keep 002's SC-002

**Constraints**: no network during translate/explain/eval; memory check unchanged; one model in
memory per process at a time; 002 binaries keep working with the published catalog; no second
inference engine (constitution 1.1.0, VI)

**Scale/Scope**: catalog grows from 3 to 5 models: Gemma 4 E4B (16 GB tier) and MADLAD-400 3B
(a backup translation model with a quality note; R1, R2); Qwen3.5 4B gains a note. Translation-only inputs are sent
one sentence at a time, each ≤ 200 tokens (R7).

All unknowns are resolved in [research.md](research.md) R1–R10, except the **Apple Silicon speed
figures**, which ship as estimates; the maintainer measures them on a Mac after the first
release (R4). The catalog stops at the 16 GB tier (R2).

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-checked after Phase 1 design.*

| Principle | Check | Result |
|---|---|---|
| I. Privacy & Offline First | no new network use; catalog downloads stay sha256-pinned to upstream commits; translation models run locally and are checked offline (SC-006) | PASS |
| II. UI-Independent Core | kind, prompt format, tiers, suitability, speed class, roles, summary and comparison all live in core; the `<2xx>` prompt is built in core (prompts in one place); `crates/llama` only gains the encoder path | PASS |
| III. Graceful Degradation & Low Memory | suitability is stricter than the load check; a slow model warns before download; a missing translation model falls back to the general model; explain without a general model shows the dictionary and says so | PASS |
| IV. Server Contract | no server in this feature; model roles map to 003's API later | N/A |
| V. Deterministic Testing | `ScriptedEngine` covers `Seq2Seq`; no CI test uses a model; tiers are tested at simulated memory | PASS |
| VI. Simplicity (1.1.0) | translation-only models run through the same llama.cpp engine (the amended rule); no new crate or dependency; catalog format 2 is a superset of format 1; tier and suitability are derived, not stored | PASS |

**Post-design re-check (after Phase 1)**: PASS. No new files beyond a per-run summary JSON and a
second catalog file. The format-2 catalog is the only compatibility cost; it is justified below.

## Project Structure

### Documentation (this feature)

```text
specs/007-model-choices/
├── plan.md              # this file
├── research.md          # Phase 0 (MADLAD spike, larger-model evals, Tower+ 2B)
├── data-model.md        # Phase 1
├── quickstart.md        # Phase 1
├── contracts/
│   ├── cli.md                          # catalog/list/use/install/import/translate/explain/eval changes, eval compare
│   └── models-catalog-v2.schema.json   # models-v2.json format 2
├── checklists/requirements.md
└── tasks.md             # /speckit-tasks (not created here)
```

### Source Code (repository root)

```text
crates/core/src/
├── sysmem.rs                 # + OFFLINEGLOSS_DEBUG_TOTAL_MEM (test-util), machine_class()
├── settings.rs               # + translate.model, model.by_language
├── llm/
│   ├── mod.rs                # + ModelKind, PromptFormat, GenInput::{Chat, Seq2Seq}
│   ├── catalog.rs            # format 2 (+ kind, prompt_format, speed, ttft_ms); tier, suitable, speed class
│   ├── models-v2.json        # built-in catalog, format 2 (models.json stays for publishing format 1)
│   ├── gguf.rs               # + t5 arch; translation-only detection (encoder + <2xx> tokens)
│   ├── registry.rs           # + roles (explain/translate), kind from catalog/GGUF, fallback
│   ├── prompt.rs             # + lang_tag prompt "<2{to}> {text}"
│   ├── translate.rs          # + one sentence per piece, ≤ 200 tokens (R7)
│   ├── service.rs            # translate via Seq2Seq for lang_tag models
│   ├── eval.rs               # + translation-only run, summary JSON, compare
│   └── memory.rs             # unchanged formula; T5 estimate path (R3)
└── test_util/llm.rs          # ScriptedEngine Seq2Seq rules
crates/core/tests/{model_catalog, model_registry, translate, eval}.rs   # extended

crates/llama/src/engine.rs    # + encoder-decoder generate path (encode → decode from start token)

crates/cli/src/
├── engine.rs                 # model resolution by role
└── cmd/{model.rs, translate.rs, explain.rs, eval.rs}
crates/cli/tests/{model.rs, translate.rs, explain.rs, eval.rs}

tools/catalog/ or crates/core/src/llm/models.json   # format 1 copy generated from v2 (general models only), R9
docs/cli.md, README.md        # tiers, translation model, compare
```

**Structure Decision**: no new crate or directory. The format-1 catalog is generated from
format 2 by a unit-tested function in core (a test checks that the committed `models.json` equals
the generated one), so the two files cannot drift.

## Implementation Notes (for /speckit-tasks)

- Order:
  1. catalog format 2 and compatibility (R9)
  2. tiers, suitability and speed display (Story 1)
  3. larger-model catalog entries from R2
  4. model roles, `translate.model` and language rules `model.by_language` (Story 2, Story 4)
  5. the Seq2Seq engine path and MADLAD (Story 2)
  6. sentence splitting
  7. eval translation-only, summary and compare (Story 3)
  8. docs and publishing both catalogs
- MADLAD's catalog entry ships only after the full eval with the CLI (not the spike) meets
  SC-004, including the reviewer rating (FR-014).
- The speed figures in the catalog come from the full-eval `.summary.json` files of the
  reference laptop; Apple figures carry `apple_estimated: true` until they are measured.
- Leading space and ASCII punctuation in MADLAD's Chinese output: trim the leading space; keep
  punctuation as produced (R1).

## Complexity Tracking

| Violation / addition | Why Needed | Simpler Alternative Rejected Because |
|-----------|------------|-------------------------------------|
| Catalog format 2 next to format 1 | 002 binaries reject unknown fields and other formats; the published catalog must not break them | changing `models.json` in place breaks `model catalog --refresh` for every 002 user |
| Second generation path (encoder-decoder) in `crates/llama` | MADLAD-400 is a T5 model; allowed by constitution 1.1.0 | a second runtime (CTranslate2/ONNX) is excluded by the constitution and adds a C++ dependency |
