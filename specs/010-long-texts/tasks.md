---

description: "Task list for feature 010 — Long Texts"
---

# Tasks: Long Texts — AI Writing Check for Whole Reports

**Input**: Design documents from `specs/010-long-texts/`

**Prerequisites**: [plan.md](plan.md), [spec.md](spec.md), [research.md](research.md),
[data-model.md](data-model.md), [contracts/cli.md](contracts/cli.md),
[contracts/http-api.md](contracts/http-api.md), [contracts/mcp-tools.md](contracts/mcp-tools.md),
[quickstart.md](quickstart.md)

**Tests**: INCLUDED. Constitution V: no real model and no network in CI; model answers are scripted
(`ScriptedEngine`), Ollama is faked. Write each story's tests first and confirm they fail.

**Organization**: by user story, in priority order. US1 alone makes long reports checkable.

**Citations**: `data-model.md §1 MAX_LONG_CHARS` = limits; `§2 Section.x`, `§2 Part.x`, `§2 Pair.x`,
`§2 SectionChoice` = dividing; `§3 CheckRequest.x` = choosing checks; `§4 Summary.x` = coverage;
`§5 Step.x` = progress; `§6 JobRequest.x`, `§6 ServerInfo.features` = server; `§7` = errors.
`M1`, `R1`–`R12` are sections of research.md.

**Research material**: the ten synthetic reports of M1 (L1–L5, versions A and B) and the scoring
script live in the session scratchpad, not in the repository; T030 turns them into evaluation texts.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependency on incomplete tasks)
- **[Story]**: US1–US5 map to the user stories in spec.md

---

## Phase 1: Setup

- [X] T001 Create `crates/core/src/write/parts.rs` and `crates/core/src/write/plan.rs` as empty modules declared in `crates/core/src/write/mod.rs`, and `crates/server/src/queued.rs` declared in `crates/server/src/lib.rs`; no new dependency in any `Cargo.toml` (plan.md Structure)

---

## Phase 2: Foundational (blocking)

### Tests (write first)

- [X] T002 [P] Numbered sections tests in `crates/core/src/write/text.rs`: section 0 only when the text before the first heading has words; a heading directly followed by another joins the next section; sections cover the whole text without gaps; the title rule of 008's `sections()` is unchanged (data-model.md §2 Section.number, §2 Section.heading, §2 Section.start, §2 Section.end, §2 Section.chars, §2 Section.summary)
- [X] T003 [P] Dividing tests in `crates/core/src/write/parts.rs`: tone parts of whole sections up to 2,000 characters; a longer section divided between paragraphs, a longer paragraph between sentences, never inside a sentence; the frame takes section 0/1 and whole sections from the end within 1,500 characters, never one twice; pair similarity and ranking (top 6, ≥ 0.25, summaries and section 0 left out, ties in text order); all spans map back to the whole text (FR-002, FR-004; R3, R4, R5, R6; data-model.md §1 TONE_PART_CHARS, §1 FRAME_END_CHARS, §1 OPENING_CHARS, §1 PAIRS, §2 Part.spans, §2 Part.sections, §2 Part.kind, §2 Pair.x)
- [X] T004 [P] Context fit tests in `crates/core/src/write/prompt.rs`: a request whose prompt tokens plus `max_tokens` reach `n_ctx` is refused with `ContextFull`; at 4,096 and 2,048 tokens every tone part and frame of the M1 sizes fits (R6; data-model.md §7)

### Implementation

- [X] T005 Limits in `crates/core/src/write/analyze.rs`: rename `MAX_MODEL_CHARS` to `SINGLE_REQUEST_CHARS`, add `MAX_LONG_CHARS` (30,000) and make `validate_length` use it; every caller of `validate_length` keeps working (data-model.md §1 SINGLE_REQUEST_CHARS, §1 MAX_LONG_CHARS)
- [X] T006 `Document::numbered_sections()` in `crates/core/src/write/text.rs` (data-model.md §2 Section.number, §2 Section.heading, §2 Section.start, §2 Section.end, §2 Section.chars, §2 Section.summary)
- [X] T007 Dividing, frame and pair ranking in `crates/core/src/write/parts.rs`, using the stop words already in `crates/core/src/write/en/` (R3, R4, R5, R6; data-model.md §2 Part.spans, §2 Part.sections, §2 Part.kind, §2 Pair.x)
- [X] T008 [P] `LlmError::ContextFull { tokens, n_ctx }` and `LlmError::AnswerCut` in `crates/core/src/llm/mod.rs`, mapped in `api_error` of `crates/core/src/api.rs` to `invalid_input` and `internal` (data-model.md §7)
- [X] T009 Fit check `prompt::fits(engine, &GenRequest)` in `crates/core/src/write/prompt.rs`, using `LlmEngine::count_tokens` and `ModelInfo::n_ctx` (R6)
- [X] T010 Coverage fields in `crates/core/src/write/mod.rs`: `Summary.not_run`, `Summary.sections`, `Summary.not_read`, `Finding.section`, all skipped when empty or absent so 008 results serialize unchanged (data-model.md §4 Summary.not_run, §4 Summary.sections, §4 Summary.not_read; §2 Finding.section)

**Checkpoint**: full CI green; nothing visible to the user has changed.

---

## Phase 3: User Story 1 — Check a whole report (Priority: P1) 🎯 MVP

**Goal**: `write check --ai` reads reports of up to 30,000 characters, with an estimate, progress
and findings placed in the whole text.

**Independent Test**: quickstart.md §2.

### Tests (write first)

- [X] T011 [P] [US1] Long path tests in `crates/core/tests/write_analyze.rs` with scripted answers: a 25,000-character report asks intent (opening), frame, tone per part, pairs, grammar, in this order; findings carry places in the whole text and `section`; next steps in the last section are not missing; none anywhere is reported once; an unreadable frame reports no missing part and names it in `not_run` (FR-006); no finding twice (FR-011); texts up to 10,000 characters send exactly the requests of 008 (FR-005, SC-006)
- [X] T012 [P] [US1] Pair tests in `crates/core/tests/write_analyze.rs`: a "same" answer quoting one sentence twice is dropped; an unplaced quote counts only at similarity ≥ 0.5 and then points to both headings (R4; data-model.md §1 PAIR_SURE)
- [X] T013 [P] [US1] Plan and estimate tests in `crates/core/src/write/plan.rs`: request counts per part and check; the estimate from the R1 figures; `remaining_secs` scaled by real ÷ estimated time (data-model.md §5 Step.Plan, §5 Step.Progress)
- [X] T014 [P] [US1] CLI tests in `crates/cli/tests/write.rs`: the plan line before the first request, progress lines on stderr when not a terminal, the `not read:` line, the over-30,000 message naming `--section` with exit 2, Ctrl-C keeps the printed findings and exits 130 (contracts/cli.md `write check --ai` on a long text)
- [X] T015 [P] [US1] Ollama tests in `crates/server/tests/ollama.rs` against the fake: every body has `num_ctx` and `truncate: false`; HTTP 400 about the context becomes `ContextFull`; `done_reason: "length"` before `num_predict` becomes `AnswerCut`; `ModelInfo::n_ctx` is the configured context (R7.1–R7.4)

### Implementation

- [X] T016 [US1] `plan.rs`: the request list, counts and estimate table from R1 in `crates/core/src/write/plan.rs` (data-model.md §5 Step.Plan, §5 Step.Progress)
- [X] T017 [US1] Long path in `crates/core/src/write/analyze.rs`: intent from the opening, frame through `Checked::parts` against the whole text, evidence by figure outside the frame, tone per part, pairs with the R4 rules, grammar unchanged; `Step::Plan` and `Step::Progress`; `AnswerCut` in a part goes to `not_read` and the check goes on (R3, R4, R5, R6; data-model.md §4 Summary.not_read, §7)
- [X] T018 [US1] Stream events `plan` and `progress` in `crates/core/src/api.rs` and `findings_event` in `crates/core/src/backend.rs`; unknown-event parsing stays `None` (contracts/http-api.md Stream events)
- [X] T019 [US1] Ollama `num_ctx`, `truncate: false`, error mapping and `n_ctx` in `crates/server/src/ollama.rs`, with the context from `model.context` or the device class default (R7.1–R7.4)
- [X] T020 [US1] CLI plan line, progress line (rewritten in a terminal), section names on tone and grammar findings, `not run:` / `not read:` lines and the 30,000 message in `crates/cli/src/cmd/write/mod.rs` and `crates/cli/src/output/findings.rs` (contracts/cli.md)
- [X] T021 [US1] API limit and docs: `text` up to 30,000 with the model part, the two events, `Finding.section` and the summary fields in `docs/api.md` with examples in the tested format (contracts/http-api.md)
- [X] T022 [US1] Long evaluation texts: at least 6 reports of 10,000–30,000 characters with planted problems in the first, middle and last thirds, at least 2 complete, built from the M1 material, in `crates/core/src/write/eval_write_v1.json`; their figures shown apart from the short texts in `crates/core/src/write/eval.rs` (FR-028; SC-002, SC-003, SC-004)
- [X] T023 [US1] Run `eval --only write` with `gemma-4-e2b-q4km` on the reference laptop: SC-001, SC-002, SC-003, SC-004, SC-005 and SC-006 into `specs/010-long-texts/research.md`; time a 30,000-character report (quickstart.md §2)

**Checkpoint**: a long report is checked end to end on the own engine and with Ollama. Stop for the
user to try it.

---

## Phase 4: User Story 2 — Run only the checks I need (Priority: P1)

**Goal**: `--only` and `only`; the model only with `--ai`, and only for the chosen checks.

**Independent Test**: quickstart.md §3.

### Tests (write first)

- [X] T024 [P] [US2] Selection tests in `crates/core/src/write/plan.rs`: the R9 table; `spelling,grammar` plans grammar batches only, without intent; a model category without the model part goes to `not_run` with `needs_ai`; pairs for another intent go to `not_run` with `not_report` (FR-013, FR-014, FR-015; data-model.md §3 CheckRequest.only, §4 Summary.not_run)
- [X] T025 [P] [US2] Rule tests in `crates/core/tests/write_rules.rs`: with `only`, rules of other categories do not run and `write.off` is not used; 30,000 characters with the AI off in under 2 s in a release-mode timing test marked `#[ignore]` (SC-007)
- [X] T026 [P] [US2] CLI tests in `crates/cli/tests/write.rs`: `--only spelling,grammar --ai` asks the scripted engine only grammar; `--only grammar` without `--ai` loads no model and prints the `needs the AI check` line; an unknown name exits 2 with the known names; no `--only` gives 008 output (US2 scenarios 1–6)

### Implementation

- [X] T027 [US2] `CheckRequest.only` in `crates/core/src/write/mod.rs`, mapped to the run's `off` list in `check_rules` and `analyze` (data-model.md §3 CheckRequest.only)
- [X] T028 [US2] Request table and `not_run` in `crates/core/src/write/plan.rs` and `crates/core/src/write/analyze.rs`, also for the 008 path (data-model.md §4 Summary.not_run)
- [X] T029 [US2] `--only` in `crates/cli/src/cmd/write/mod.rs` with the category parser of 008, and the summary lines (contracts/cli.md Shared options)
- [X] T030 [US2] `only` in `docs/api.md` with a tested example (contracts/http-api.md `POST /v1/write/check`)

**Checkpoint**: spelling and grammar alone on a long report take only the grammar time.

---

## Phase 5: User Story 3 — Check only the section I changed (Priority: P2)

**Goal**: `write sections`, `--section`, `sections`, `/v1/write/sections`, `list_sections`.

**Independent Test**: quickstart.md §4.

### Tests (write first)

- [X] T031 [P] [US3] Choice tests in `crates/core/src/write/parts.rs`: numbers and headings (case and punctuation ignored); unknown or twice-matching heading is `invalid_input` with the list; the 30,000 limit on the chosen sections together (data-model.md §2 SectionChoice)
- [X] T032 [P] [US3] Analyze tests in `crates/core/tests/write_analyze.rs`: with chosen sections all findings lie in them with whole-text places; `missing_part` and `main_message` in `not_run` with `whole_text`; pairs only among the chosen; the intent from the opening of the whole text (FR-017; R9)
- [X] T033 [P] [US3] CLI tests in `crates/cli/tests/write.rs`: `write sections` table and `--json`; `--section` twice; unknown heading exits 2 with the list on stderr (contracts/cli.md `write sections`)
- [X] T034 [P] [US3] Route and MCP tests in `crates/server/tests/routes.rs` and `crates/server/tests/mcp_http.rs`: `/v1/write/sections` instant and never waiting for the permit; `list_sections`; `sections` in `check_text` (contracts/http-api.md `POST /v1/write/sections`; contracts/mcp-tools.md)

### Implementation

- [X] T035 [US3] `SectionChoice` resolution in `crates/core/src/write/parts.rs` and `CheckRequest.sections` in `crates/core/src/write/mod.rs`; analyze and rules read only the chosen sections (data-model.md §2 SectionChoice, §3 CheckRequest.sections)
- [X] T036 [US3] `SectionsRequest`/`SectionsResult` in `crates/core/src/api.rs`, `info.operations` gains `write_sections`
- [X] T037 [US3] `/v1/write/sections` in `crates/server/src/routes.rs` and `crates/server/src/ops.rs`; `list_sections` and the new `check_text` fields in `crates/server/src/mcp.rs` (contracts/mcp-tools.md)
- [X] T038 [US3] `write sections` and `--section` in `crates/cli/src/cmd/write/mod.rs`; remote path in `crates/remote/src/backend.rs`
- [X] T039 [US3] `/v1/write/sections`, `sections` and `list_sections` in `docs/api.md` with tested examples

**Checkpoint**: one section of a long report is checked in a minute or two.

---

## Phase 6: User Story 4 — Others can use the server during a long check (Priority: P2)

**Goal**: each model request of a check is its own worker job (R8).

**Independent Test**: quickstart.md §5.

### Tests (write first)

- [X] T040 [P] [US4] Worker tests in `crates/server/tests/worker.rs`: a translation submitted during a scripted check starts after at most one check request (SC-008) and never gets `busy` while a check request holds the permit; `busy` still comes after `queue_wait` behind a non-check job; dropping the check's handle cancels the running request and no further one starts (FR-023, FR-024; data-model.md §6 JobRequest.WriteModel, §6 JobRequest.Generate)
- [X] T041 [P] [US4] Stream test in `crates/server/tests/stream.rs`: the same findings with and without a request in between; `plan` and `progress` events arrive in order

### Implementation

- [X] T042 [US4] `Backend::write_model` and `Backend::write_generate` in `crates/core/src/backend.rs`, `crates/core/src/backend/local.rs` and the Ollama backend in `crates/server/src/ollama.rs` (data-model.md §6 JobRequest.WriteModel, §6 JobRequest.Generate)
- [X] T043 [US4] Job kinds `WriteModel` and `Generate` and the busy rule in `crates/server/src/worker.rs` (data-model.md §6 JobRequest.WriteModel, §6 JobRequest.Generate)
- [X] T044 [US4] `QueuedEngine` in `crates/server/src/queued.rs`: `generate` submits one `Generate` job and waits; `model_info` and `count_tokens` from the `WriteModel` answer; cancel passes through (R8)
- [X] T045 [US4] `ops::WriteCheck` runs `analyze` on a blocking thread with `QueuedEngine` in `crates/server/src/ops.rs`; the note when the model had to be loaded again; MCP progress notifications from `plan`/`progress` in `crates/server/src/mcp.rs` (contracts/mcp-tools.md)
- [X] T046 [US4] Waiting on a shared server in `docs/server.md` and `docs/api.md` (contracts/http-api.md Waiting on a shared server)

**Checkpoint**: a translation on the server answers within one check request.

---

## Phase 7: User Story 5 — No text is cut without a message (Priority: P2)

**Goal**: FR-026 for every engine and operation.

**Independent Test**: quickstart.md §6; spec US5.

### Tests (write first)

- [X] T047 [P] [US5] Own engine test in `crates/llama/src/engine.rs` (unit, no model): the answer budget is checked before generating, and a request whose prompt leaves fewer than `max_tokens` fails with `ContextFull` instead of a smaller `max_tokens`; reaching the end of the context while generating gives `AnswerCut`
- [X] T048 [P] [US5] Ollama test in `crates/server/tests/ollama.rs`: a fake answer with `prompt_eval_count` below half of the estimate gives `engine_unavailable` "too old"; translation and explanation through Ollama return `ContextFull` and `AnswerCut` unchanged (R7.5; FR-026)
- [X] T049 [P] [US5] Start-and-end test in `crates/core/tests/write_analyze.rs`: for a 30,000-character report the scripted engine receives the first and the last sentence of the text in the frame request (SC-009)

### Implementation

- [X] T050 [US5] Answer budget and `AnswerCut` in `crates/llama/src/engine.rs` (R7)
- [X] T051 [US5] Prompt-count check of R7.5 in `crates/server/src/ollama.rs`
- [X] T052 [US5] Translation chunking and explanation honour `ContextFull`/`AnswerCut` in `crates/core/src/llm/translate.rs`, `crates/core/src/llm/service.rs` and `crates/core/src/llm/explain.rs` (no silent shortening; translation's 10,000 limit unchanged)
- [X] T053 [US5] Memory: a test in `crates/core/tests/memory.rs` that a long check loads with the same `n_ctx` as a short one (FR-027; R12)

**Checkpoint**: no engine shortens a request without an error.

---

## Phase 8: Polish & Cross-Cutting

- [X] T054 Wordings in long texts: context = the finding's section, divided like a tone part over 2,000 characters, in `crates/core/src/write/wording.rs`; tests in `crates/core/tests/write_wording.rs` (FR-019; R10)
- [X] T055 `write review` passes `--only` and `--section` in `crates/cli/src/cmd/write/review.rs` and `crates/core/src/write/review.rs`; tests in `crates/cli/tests/write_review.rs` (FR-019)
- [X] T056 `info.features` in `crates/core/src/api.rs` and `crates/server/src/ops.rs`; the remote client reads it and prints the "server is older" line, keeping the rule part, in `crates/remote/src/backend.rs` and `crates/cli/src/cmd/write/mod.rs`; tests in `crates/remote/tests/contract.rs` (FR-025; R11; data-model.md §6 ServerInfo.features)
- [X] T057 Compatibility: the recorded 003 and 008 clients in `crates/server/tests/compat.rs` pass unchanged (SC-010)
- [X] T058 [P] Privacy: `crates/server/tests/privacy.rs` covers sections, headings and the new events — nothing in logs (FR-029)
- [X] T059 [P] `docs/cli.md`, `docs/server.md`, `README.md` and `docs/roadmap.md` (row 010): long texts, `--only`, `--section`, `write sections`, times, the limits of tone and missing parts from R3 and R5
- [X] T060 Run all of `specs/010-long-texts/quickstart.md`, including fmt, clippy, tests and the build without `local`, and record the results there; SC-008 and SC-009 with Ollama `gemma4:e2b`

---

## Phase 9: Follow-ups after the merge

From research.md E1 "Follow-up" and F; asked for by the maintainer on 2026-12-24.

- [X] T061 [P] A goal and next steps need 3 words: `crates/core/src/write/analyze.rs`, test in `crates/core/tests/write_analyze.rs` (F1)
- [X] T062 [P] Pairs by shared figures: `crates/core/src/write/parts.rs`, `analyze.rs`; tests there and in `crates/core/tests/write_analyze.rs` (F2)
- [X] T063 Harsh sentences: `prompt::harsh` and `prompt::rude` in `crates/core/src/write/prompt.rs`, used in `long.rs`; snapshot and tests (F3)
- [X] T064 The wording of the long evaluation texts (F4)
- [X] T065 Evaluation of the long texts, results in research.md F5

---

## Dependencies & Execution Order

- **Setup → Foundational**: block everything.
- **US1 (Phase 3)**: needs Phase 2. T016 before T017; T022 before T023. T019 can go beside T016–T018.
- **US2 (Phase 4)**: needs T016–T017 (`plan.rs`, long path).
- **US3 (Phase 5)**: needs US1; uses the selection of US2 for `not_run` (T028 before T035).
- **US4 (Phase 6)**: needs US1 (events and long path); independent of US2 and US3.
- **US5 (Phase 7)**: needs T008–T009; T019 (Ollama mapping) from US1.
- **Polish (Phase 8)**: after the stories; T056 after US2 and US3 (it names their features).

### Within each story

Tests first (must fail), then core, then server and remote, then CLI, then docs and the manual check.
Tasks that change the same file (`analyze.rs`, `cmd/write/mod.rs`, `tests/write_analyze.rs`,
`tests/write.rs`) are done one after the other, also when marked [P] against other files.

## Parallel Examples

```text
# Phase 2 tests:  T002 text.rs   T003 parts.rs   T004 prompt.rs
# US1 tests:  T011 + T012 write_analyze.rs (one after the other)   T013 plan.rs   T014 cli write.rs   T015 ollama.rs
# US1 implementation:  T016 → T017 → T018;  T019 Ollama beside them
# US3 tests:  T031 parts.rs   T032 write_analyze.rs   T033 cli write.rs   T034 routes + mcp
# US4 tests:  T040 worker.rs   T041 stream.rs
# US5 tests:  T047 engine.rs   T048 ollama.rs   T049 write_analyze.rs
```

## Implementation Strategy

1. **MVP**: Phases 1–3. Long reports are checked; stop for the user to try it.
2. **US2**: choosing checks, the everyday shortcut.
3. **US3, US4**: sections, and the server stays usable.
4. **US5**: no engine shortens a request.
5. Polish, then the pull request.
