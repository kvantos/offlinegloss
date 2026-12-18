# Implementation Plan: Long Texts

**Branch**: `010-long-texts` | **Date**: 2026-12-18 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/010-long-texts/spec.md`

## Summary

The AI writing check of 008 reads texts of up to 30,000 characters. Texts up to 10,000 stay exactly
as in 008, because research showed that dividing them finds less (R2). A longer text is read in a
different way per check: grammar in batches of five sentences as before; tone per part of at most
2,000 characters made of whole sections; missing parts and the main message from one "frame"
request on the opening and the ending (R3); repeated sections by asking the model about the six
pairs of sections with the most words in common (R4). A report of 30,000 characters takes about 25
minutes on the reference laptop. Users choose checks (`--only`) and sections (`--section`), and the
model runs only with `--ai`. On the server each model request of a check is its own worker job, so
other apps get the model between two of them (R8). Ollama gets `num_ctx`, and every engine fails
with an error instead of cutting a request (R7). Details: [research.md](research.md).

## Technical Context

**Language/Version**: Rust stable, edition 2024, MSRV 1.88 (workspace).

**Primary Dependencies**: existing ones only.

**Storage**: none new. Texts, sections and findings are not stored (FR-029).

**Testing**: pure functions for dividing, the frame, pair ranking, check selection and the estimate;
`ScriptedEngine` for the long path, the CLI, the server (turn-taking with a second client, leaving)
and MCP; a fake Ollama for `num_ctx`, the 400 error and `done_reason: "length"`; compatibility test
with the recorded 003 and 008 clients. No model or network in CI. Long evaluation texts run only in
`eval`.

**Target Platform**: Linux and macOS CLI and server; core also builds for Android (005).

**Project Type**: Cargo workspace; library crates and CLI.

**Performance Goals**: 30,000 characters in under 35 minutes (estimated 25, R1); with the AI off,
30,000 characters in under 2 s; a waiting server request starts after at most one check request.

**Constraints**: offline; no text in files or logs; additive API v1; no request shortened without an
error; no more memory than 008; results as they arrive; every request cancellable.

**Scale/Scope**: 3 new kinds of model request use (frame, tone part, pair) on the 4 prompts of 008;
1 new CLI command (`write sections`) and 2 options; 1 new API path and 3 request fields; 1 new MCP
tool; 2 worker job kinds; at least 6 long evaluation texts.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-checked after Phase 1 design.*

| Principle | Check | Result |
|---|---|---|
| I. Privacy & Offline First | nothing new is stored or logged; parts go only to the configured engine, as in 008 | PASS |
| II. UI-Independent Core | dividing, frame, pairs, selection, estimate and prompts in `core::write`; the server only queues requests | PASS |
| III. Graceful Degradation | instant findings always first; an unreadable part is named and the rest still counts; an old server leads to a message, not a failure | PASS |
| IV. Stable Server Contract | one new path, three optional fields, new stream events, `info.features`; nothing changed or removed; examples in `docs/api.md` tested | PASS |
| V. Deterministic Testing | dividing and ranking are pure; model answers scripted; Ollama faked; real models only in `eval` | PASS |
| VI. Simplicity | no new crate or dependency; the analyzer stays one function; turn-taking reuses the worker's permit (R8) | PASS |

**Post-design re-check (after Phase 1)**: PASS. No entry in Complexity Tracking.

**Spec changes from research** (confirmed 2026-12-18, applied to spec.md): FR-006 — a part is missing when it is not
where readers look for it (goal and main message in the opening, next steps in the ending, evidence
anywhere), because the union over sections misses 5 of 6 (R3). FR-007 — tone per part of at most
2,000 characters made of whole sections, naming the section of the quote (R5).

## Project Structure

### Documentation (this feature)

```text
specs/010-long-texts/
├── spec.md
├── plan.md
├── research.md          # M1, R1–R12
├── data-model.md
├── quickstart.md
├── contracts/           # cli.md, http-api.md, mcp-tools.md
└── tasks.md             # /speckit-tasks
```

### Source Code (repository root)

```text
crates/core/src/
├── write/
│   ├── mod.rs           # CheckRequest.only, .sections; Coverage in the summary; limits
│   ├── text.rs          # sections with numbers and lengths (joined empty headings)
│   ├── parts.rs         # NEW: dividing into parts, the frame, pair ranking, section choice
│   ├── plan.rs          # NEW: which requests run for the chosen checks; the time estimate
│   ├── analyze.rs       # long path: frame, tone per part, pairs; Step::Plan and Step::Progress
│   ├── prompt.rs        # fit check against the context (no new prompts)
│   ├── wording.rs       # context = the finding's section for long texts
│   ├── review.rs        # --only, --section
│   └── eval.rs          # long texts in their own group; eval_write_v1.json gains them
├── api.rs               # SectionsRequest/Result, progress events, info.features
├── backend.rs           # write_model, write_generate
├── backend/local.rs     # the two methods
└── llm/mod.rs           # LlmError::AnswerCut (answer stopped by the context)
crates/llama/src/engine.rs    # error instead of a silently smaller max_tokens
crates/remote/src/backend.rs  # new fields, features check, sections path
crates/server/src/
├── worker.rs            # JobRequest::WriteModel, ::Generate; busy only for non-check holders
├── queued.rs            # NEW: QueuedEngine (an LlmEngine that submits one job per request)
├── ops.rs               # WriteCheck runs analyze with QueuedEngine; sections
├── ollama.rs            # num_ctx, truncate: false, 400 and "length" mapping, n_ctx
├── routes.rs, mcp.rs    # /v1/write/sections, list_sections, new fields
crates/cli/src/cmd/write/     # sections, --only, --section, estimate and progress lines
docs/api.md, docs/cli.md, docs/server.md, README.md, docs/roadmap.md
```

**Structure Decision**: two new core modules (`parts.rs`, `plan.rs`) and one server module
(`queued.rs`); the rest are additions to existing files.

## Design notes

- **Long path in `analyze`** (text or chosen sections over 10,000 characters): intent from the
  opening (≤ 2,000 characters) when not given → frame (parts, main message) → tone per part →
  pairs (reports) → grammar batches. Each request gets its text from `parts.rs` with its place in
  the whole text; the checks of 008 (`Checked`) run against the whole text. Short texts take the
  008 path unchanged.
- **Plan before requests**: `plan.rs` turns the chosen categories, the intent (given or proposed)
  and the parts into the list of requests, its count and an estimate (R1). It is sent as
  `Step::Plan` after the intent and before the next request; `Step::Progress` follows each request.
- **One limit table**: `MAX_MODEL_CHARS` (10,000) becomes the single-request size; a new
  `MAX_LONG_CHARS` (30,000) is the limit of `validate_length`, which all callers already use.
- **Selection** maps `only` to an `off` list for this run and to the request table of R9; checks
  left out, sections not read and requests without a readable answer all go to `Coverage`.
- **Turn-taking** (R8) lives only in the server: `QueuedEngine` + two job kinds. The CLI and the
  local backend keep their one call.

## Phases (for /speckit-tasks)

1. **Foundation**: limits, sections with numbers, `parts.rs` (dividing, frame, ranking), context fit
   check, `LlmError::AnswerCut`, Coverage type. Pure functions with tests.
2. **US1 (P1)**: long path in `analyze`, plan and estimate, progress events, CLI lines, Ctrl-C;
   Ollama `num_ctx` and error mapping (needed for US1 on a server with Ollama); long evaluation
   texts and their first figures.
3. **US2 (P1)**: `--only` / `only`, request table, summary of what did not run.
4. **US3 (P2)**: `write sections`, `--section` / `sections`, `/v1/write/sections`, `list_sections`.
5. **US4 (P2)**: `QueuedEngine`, worker job kinds, busy rule, leaving; turn-taking tests.
6. **US5 (P2)**: the rest of FR-026: own engine answers cut by the context, translation and
   explanation paths, the old-Ollama check (R7.5).
7. **Polish**: wordings and review in long texts (R10), `info.features` and the old-server message
   (R11), docs, compatibility test, quickstart run, SC figures recorded.

## Risks

| Risk | Handling |
|---|---|
| The frame's leniency: a sentence that describes the report is taken as its goal (3 of 10 missed) | same behaviour as 008 on short texts; SC-002 measured on the long evaluation set; prompt work stays in 008 |
| Single harsh sentences are rarely found by the tone request (1 of 9) | the instant rule `harsh` covers phrases; documented as a limit; tone prompt work belongs to 008 |
| Rewritten quotes lose repeated pairs | similarity ≥ 0.5 rule (R4); SC-004 measured on the evaluation set |
| The estimate is far off on slower machines | corrected after every request (R1); storing the speed can follow |
| Another app switches the model between check requests | the model is loaded again; correct but slower; noted in the output |
| 25 minutes is still long | `--only` and `--section` (US2, US3); the user's own test of the release decides further work |

## Complexity Tracking

No violations.
