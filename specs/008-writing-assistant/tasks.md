---

description: "Task list for feature 008 — Writing Assistant"
---

# Tasks: Writing Assistant — Check and Improve Your Own English Text

**Input**: Design documents from `specs/008-writing-assistant/`

**Prerequisites**: [plan.md](plan.md), [spec.md](spec.md), [research.md](research.md),
[data-model.md](data-model.md), [contracts/cli.md](contracts/cli.md),
[contracts/http-api.md](contracts/http-api.md), [contracts/mcp-tools.md](contracts/mcp-tools.md),
[quickstart.md](quickstart.md)

**Tests**: INCLUDED. Constitution V: no real model and no network in CI. Write each story's tests
first and confirm they fail before implementing.

**Organization**: by user story, in priority order. US1 alone is a usable tool without any model.

**Citations**: `data-model.md §1 CheckRequest.x` = input; `§2 Finding.x` = findings and summary;
`§3` = intents and audiences; `§4 Profile.x` = limits; `§5 table.column` = stored data; `§6` = model
requests. `R1`–`R10` and `S1` are sections of research.md. "Design inputs" is
`docs/writing-assistant-inputs.md`.

**Spike material**: `spike/requests.jsonl` has the final prompts and grammars as sent,
`spike/answers-*.jsonl` the real answers of three models (from the first run and the held-out run),
`spike-cases.json` the texts. All of it is synthetic.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependency on incomplete tasks)
- **[Story]**: US1–US6 map to the user stories in spec.md

---

## Phase 1: Setup

- [X] T001 Create the module skeleton `crates/core/src/write/` (`mod.rs`, `text.rs`, `rules/mod.rs`, `profile.rs`, `intent.rs`, `en/mod.rs`) and export it from `crates/core/src/lib.rs`; no new dependency in any `Cargo.toml` (R1)
- [X] T002 [P] Copy the recorded answers to `crates/core/tests/fixtures/write/` as test fixtures, one JSONL per model, from `specs/008-writing-assistant/spike/answers-*.jsonl` (constitution V)

---

## Phase 2: Foundational (blocking)

### Tests (write first)

- [X] T003 [P] Text model tests in `crates/core/src/write/text.rs`: every block kind of data-model.md §1 Document; abbreviations, decimals, initials and URLs do not end a sentence; headings, list items and lines without a period are not joined; quoted replies, code, links, addresses and paths are opaque or skipped and not counted; CRLF, emoji and typographic quotes keep `text[start..end] == quote`; byte to character conversion (R2; spec Edge Cases)
- [X] T004 [P] Settings tests in `crates/core/src/settings.rs`: default, range and reset of every `write.*` key; an unknown category in `write.off` is a configuration error (contracts/cli.md Settings; data-model.md §4 Profile.sentence_words, §4 Profile.hard_words, §4 Profile.paragraph_sentences, §4 Profile.body_sentences, §4 Profile.grade)
- [X] T005 [P] Migration test in `crates/core/tests/userdata.rs`: a database at version 3 migrates to 4 and keeps its rows; the three new tables exist with their constraints (data-model.md §5 write_words.word, §5 write_dismissed.mark, §5 write_key.id)

### Implementation

- [X] T006 Result types in `crates/core/src/write/mod.rs`, with serde names equal to the wire shapes: `CheckRequest`, `CheckResult`, `Finding`, `Place`, `Category`, `Origin`, `Priority`, `Summary` (data-model.md §1 CheckRequest.text, §1 CheckRequest.parts, §2 Finding.id, §2 Finding.category, §2 Finding.rule, §2 Finding.origin, §2 Finding.priority, §2 Finding.places, §2 Finding.reason, §2 Finding.suggestions, §2 Finding.hidden; contracts/http-api.md)
- [X] T007 Text model in `crates/core/src/write/text.rs`: blocks, sentences, words, spans, syllables and Flesch–Kincaid grade (R2)
- [X] T008 [P] Intents and audiences in `crates/core/src/write/intent.rs`: names, the parts of each intent and the profile each selects, for every row of data-model.md §3
- [X] T009 [P] Profiles in `crates/core/src/write/profile.rs` and the `write.*` keys in `crates/core/src/settings.rs`, with the profile selection order of contracts/cli.md `--profile` (data-model.md §4 Profile.sentence_words, §4 Profile.hard_words, §4 Profile.paragraph_sentences, §4 Profile.body_sentences, §4 Profile.grade)
- [X] T010 [P] Migration 4 in `crates/core/src/userdata/db.rs` (data-model.md §5 write_words.word, §5 write_words.added_at, §5 write_dismissed.mark, §5 write_key.id, §5 write_key.key)

**Checkpoint**: full CI green; nothing visible to the user has changed.

---

## Phase 3: User Story 1 — See instantly what makes a text hard to read (Priority: P1) 🎯 MVP

**Goal**: `offlinegloss write check` with rules only: highlights, reasons, summary; no model.

**Independent Test**: quickstart.md §2, with networking off and no model installed.

### Tests (write first)

- [X] T011 [P] [US1] Rule fixtures in `crates/core/tests/write_rules.rs`: for every `rule`-origin category of data-model.md §2 at least two texts that match and two that only look like a match ("family", "is interested", "must" in a document); limits differ between profiles; overlaps and grouped places per FR-012; a text above 100,000 characters and a non-English text are declined (FR-006 to FR-010, FR-012)
- [X] T012 [P] [US1] Spelling tests in `crates/core/tests/write_spelling.rs` with a small English–English fixture dictionary: built-in list, "every sense is a misspelling", regular forms, unknown lowercase word reported once with all places, names and `'s` not reported, own words respected, skipped with a note without such a dictionary (R3; FR-011)
- [X] T013 [P] [US1] Evaluation set test in `crates/core/tests/write_eval_rules.rs`: rules against the expected rule findings of `eval_write_v1.json`; fails below 95 % found or above 10 % wrong (SC-002)
- [X] T014 [P] [US1] CLI tests in `crates/cli/tests/write.rs`: argument, file and stdin; none or two inputs, empty text and invalid UTF-8 exit 2; output snapshot without color where every highlight is still visible; findings exit 0; `--json`; no findings; same output twice (contracts/cli.md Input, `write check`; FR-001 to FR-005)
- [X] T015 [P] [US1] Privacy test in `crates/cli/tests/write.rs`: after checks of a text with marker words, no file in the data directory contains them and the history is empty (FR-031, SC-007)

### Implementation

- [X] T016 [US1] English data in `crates/core/src/write/en/`: `LanguageRules` with the word and phrase lists, filler, `-ly` exceptions, harsh and vague words, irregular participles, states, about 150 misspellings, reasons and key language, written from design inputs §2 and §4 in own words; nothing copied or quoted from the maintainer's private notes; IBCS attribution kept (FR-006, FR-038)
- [X] T017 [P] [US1] Sentence and paragraph rules in `crates/core/src/write/rules/sentences.rs`: `long_sentence`, `hard_to_read` (data-model.md §2)
- [X] T018 [P] [US1] Word rules in `crates/core/src/write/rules/words.rs`: `simpler_word`, `filler`, `harsh`, `vague`, `mechanics` (data-model.md §2)
- [X] T019 [P] [US1] Passive rule in `crates/core/src/write/rules/passive.rs` (R2)
- [X] T020 [P] [US1] Email structure rule in `crates/core/src/write/rules/structure.rs`: subject, greeting, closing, body length (FR-009)
- [X] T021 [P] [US1] Consistency and list rules in `crates/core/src/write/rules/consistency.rs` and `crates/core/src/write/rules/lists.rs`: `consistency`, `parallelism`, `redundant` (data-model.md §2)
- [X] T022 [P] [US1] Spelling rule in `crates/core/src/write/rules/spelling.rs` over the enabled dictionaries with English as source and target (R3)
- [X] T023 [US1] `check_rules()` in `crates/core/src/write/mod.rs`: language check, all rules, categories that are off, overlaps, order, ids, summary with `skipped` and `off` (data-model.md §2 Finding.id, §2 Finding.priority, §2 Finding.places, §2 Finding.suggestions)
- [X] T024 [US1] Evaluation texts in `crates/core/src/write/eval_write_v1.json`: the 30 spike texts plus at least 10 new ones for `email`, `reply`, `report` with overlapping sections, and `contractions`; at least 10 complete texts with fitting tone; new texts split into `dev` and `held_out`; expected rule findings for all, written from the rule definitions and not from the program's output (R10; FR-037)
- [X] T025 [US1] `write check` without `--ai` in `crates/cli/src/cmd/write.rs` and `crates/cli/src/main.rs`, highlights and finding table in `crates/cli/src/output.rs` (contracts/cli.md `write check`)
- [X] T026 [US1] Measure SC-001 with a 1,000-word text in a release build on this laptop; run quickstart.md §2 and note the results in `specs/008-writing-assistant/quickstart.md`

**Checkpoint**: the instant check is usable every day. The maintainer can start trying it.

---

## Phase 4: User Story 2 — Check that the text does its job for this reader (Priority: P1)

**Goal**: `--ai` adds missing parts, main message, tone and grammar after the rule findings.

**Independent Test**: quickstart.md §3.

### Tests (write first)

- [X] T027 [P] [US2] Prompt and grammar snapshots in `crates/core/src/write/prompt.rs`: intent, parts for all eight intents, tone for all four audiences, grammar; text stays between the markers also when it contains the marker or instructions (R4; data-model.md §6)
- [X] T028 [P] [US2] Answer check tests in `crates/core/tests/write_analyze.rs` against the recorded answers in `crates/core/tests/fixtures/write/`: the checked figures of S1 are reproduced for all three models, apart from changes by the signature check that came later; plus hand-written answers for invented quotes, unreadable output, unchanged or comma-only corrections, a contact that is only the signature, dates without a digit or weekday (R4; FR-020)
- [X] T029 [P] [US2] Analysis tests in `crates/core/tests/write_analyze.rs` with `ScriptedEngine`: one retry, then the request is listed in `skipped` and the others count; no late-message finding for apologies, `indirect` or a main message not found; contractions at most once, only for manager and external; proposed intent marked; cancel between and inside requests; translation-only models refused (FR-013 to FR-022)
- [X] T030 [P] [US2] CLI tests in `crates/cli/tests/write.rs` with the scripted engine: rule findings printed before the AI part; no model exit 6, memory 7, Ctrl-C 130, each with the rule findings kept; more than 10,000 characters exit 2 after the rules; the options of `explain` without `--ai` exit 2 and name it; `--json` with `model.error`; a text with instructions is checked as text (contracts/cli.md `write check`; FR-021)

### Implementation

- [X] T031 [US2] Model requests in `crates/core/src/write/prompt.rs` with `WRITE_PROMPT_VERSION`, starting from `specs/008-writing-assistant/spike/requests.jsonl`; worked examples for `email` and `reply`, which the spike did not have (R4)
- [X] T032 [US2] `write_analyze` runner and answer checks in `crates/core/src/write/analyze.rs`; `missing_part`, `main_message`, `tone` and `grammar` findings with reasons from core (R4; data-model.md §2 Finding.reason, §2 Finding.priority, §6)
- [X] T033 [US2] Wire types and `StreamEvent::Findings` in `crates/core/src/api.rs`, `Backend::write_analyze` in `crates/core/src/backend.rs` with a default "not offered" answer, and its `LocalBackend` implementation in `crates/core/src/backend/local.rs` (R8; contracts/http-api.md)
- [X] T034 [US2] `--ai`, `--intent`, `--audience`, `--indirect` and the options of `explain` in `crates/cli/src/cmd/write.rs`; results appear as each request finishes; tone and intent lines (contracts/cli.md)
- [X] T035 [US2] Writing evaluation in `crates/core/src/write/eval.rs` and `eval --only write` in `crates/cli/src/cmd/eval.rs`: missing parts, false parts, tone, intent, grammar, usable answers and time, `dev` and `held_out` separately; `eval compare` refuses mixed kinds (R10; contracts/cli.md `eval --only write`)
- [X] T036 [US2] Baseline evaluation with `gemma-4-e2b-q4km` on the prompts of the spike, before the prompt order changes; add the figures to `specs/008-writing-assistant/research.md` S1 (R5)
- [X] T037 [US2] Keep the common beginning of consecutive prompts in `crates/llama/src/engine.rs`, with a test that the tokens generated are the same with and without reuse; reorder the prompts in `crates/core/src/write/prompt.rs` (text first, task after) (R5). *Result: reuse kept; the reordering was tried and dropped (research.md S1)*
- [X] T038 [US2] **Gate**: evaluate again with `gemma-4-e2b-q4km`, tuning only on `dev`; keep the reordering only if the figures stay as good; record held-out figures and the time of the 202-word email in `specs/008-writing-assistant/research.md`; compare with SC-003, SC-004 and SC-005. A missed target goes to the maintainer before US3 starts. *Result: SC-003 and SC-005 met, SC-004 was missed (67 s instead of 60 s) and accepted by the maintainer*

**Checkpoint**: both P1 stories work on one computer.

---

## Phase 5: User Story 3 — Get other wordings for one finding (Priority: P2)

**Goal**: up to three alternatives for one place.

**Independent Test**: quickstart.md §4, first command.

### Tests (write first)

- [X] T039 [P] [US3] Wording tests in `crates/core/tests/write_wording.rs`: recorded answers and hand-written bad ones; dropped when equal to the original, unfinished, or with a digit, month or weekday that is not in the sentence; `[day, time]` allowed; at most three (R7; FR-023, FR-024)
- [X] T040 [P] [US3] CLI tests in `crates/cli/tests/write.rs`: `--finding N` has the number of `write check`; `--quote` not in the text exit 1; no usable wording exit 0 with its message; the file is unchanged (contracts/cli.md `write wordings`)

### Implementation

- [X] T041 [US3] Wording request and checks in `crates/core/src/write/wording.rs`, `Backend::write_wordings` in `crates/core/src/backend.rs` and `crates/core/src/backend/local.rs` (R7)
- [X] T042 [US3] `write wordings` in `crates/cli/src/cmd/write.rs` (contracts/cli.md `write wordings`)
- [X] T043 [US3] 30 findings for wordings in `crates/core/src/write/eval_write_v1.json` and their output in the report of `eval --only write` as a list the maintainer can rate (R10; SC-006)

**Checkpoint**: a finding can be turned into a fix.

---

## Phase 6: User Story 4 — Go through the findings and decide on each (Priority: P2)

**Goal**: `write review`, dismissed findings and own words. Uses US3 only for the `w` answer.

**Independent Test**: quickstart.md §4, the review.

### Tests (write first)

- [X] T044 [P] [US4] Working copy tests in `crates/core/tests/write_review.rs`: accepting or editing changes only that place, later places stay right, rules run again on the changed text, line endings and other bytes are kept (R9; FR-026)
- [X] T045 [P] [US4] Dismissal tests in `crates/core/tests/write_marks.rs`: hidden after edits in other sentences, back after editing the sentence, restore, clear; two installations give different marks; the database holds no text of the finding; own words add, list, remove (R6; data-model.md §5 write_words.word, §5 write_dismissed.mark, §5 write_key.key; FR-028, FR-031)
- [X] T046 [P] [US4] Review tests in `crates/cli/tests/write_review.rs`, with a hidden test hook for the terminal check: each decision; `q`, Ctrl-C and Enter at the last question write nothing; changed file exit 4 and not overwritten; `--out`, also when the file exists; no terminal exit 2 (contracts/cli.md `write review`; FR-027, SC-007)

### Implementation

- [X] T047 [P] [US4] Own words, marks and key in `crates/core/src/userdata/write_marks.rs` (R6; data-model.md §5 write_words.word, §5 write_dismissed.mark, §5 write_key.key)
- [X] T048 [P] [US4] Working copy and safe saving in `crates/core/src/write/review.rs` (R9)
- [X] T049 [US4] Hidden findings, the hidden count and `--show-hidden` in `crates/cli/src/cmd/write.rs`; own words in the spelling rule everywhere (data-model.md §2 Finding.hidden)
- [X] T050 [US4] `write review`, `write words` and `write dismissed` in `crates/cli/src/cmd/write.rs` (contracts/cli.md)

**Checkpoint**: the maintainer can use the assistant on their own emails from start to end.

---

## Phase 7: User Story 5 — Adjust the advice to the kind of text (Priority: P3)

**Goal**: limits, categories and defaults are changed with `config set`.

**Independent Test**: quickstart.md §5.

- [X] T051 [P] [US5] CLI tests in `crates/cli/tests/write.rs`: the three acceptance scenarios of US5; default profile and audience; `--profile` wins over the setting; bad values exit 2 and name the range (FR-029, FR-030)
- [X] T052 [US5] `write.*` in `crates/cli/src/cmd/config.rs`, an empty value resets; the summary in `crates/cli/src/output.rs` names the categories that are off (contracts/cli.md Settings)

**Checkpoint**: advice that does not fit can be changed.

---

## Phase 8: User Story 6 — Use the writing check from other apps and AI assistants (Priority: P3)

**Goal**: two API operations, two MCP tools, and the CLI with a server.

**Independent Test**: quickstart.md §6.

### Tests (write first)

- [X] T053 [P] [US6] Route tests in `crates/server/tests/routes.rs` and `crates/server/tests/stream.rs`: shapes, limits and `invalid_input` cases; failed model part with and without `rules`; event order with `findings` first; wording positions (contracts/http-api.md)
- [X] T054 [P] [US6] Worker and privacy tests in `crates/server/tests/worker.rs` and `crates/server/tests/privacy.rs`: rule checks answer while a generation runs; a client that leaves stops all requests of an analysis; no checked text in files or log (FR-031, FR-035)
- [X] T055 [P] [US6] Contract test in `crates/remote/tests/contract.rs`: `write_analyze` and `write_wordings` give the same results as `LocalBackend`; a 003 server gives "does not offer" with the version; new v1 fixtures and the unchanged 003 ones in `crates/server/tests/compat.rs` (SC-008)
- [X] T056 [P] [US6] MCP tests in `crates/cli/tests/mcp.rs` and `crates/server/tests/mcp_http.rs`: both tools, `quote` not in the text, instant answer without a model; no tool and no API operation returns a rewritten whole text (contracts/mcp-tools.md; FR-025, FR-034)
- [X] T057 [P] [US6] CLI tests in `crates/cli/tests/server_client.rs`: rules run locally, only the model part uses the server, and without `--ai` nothing is sent to it; unreachable or older server keeps the rule findings; CLI, API and MCP give the same rule findings for all evaluation texts (FR-032, FR-036, SC-008)

### Implementation

- [X] T058 [US6] `write_check` and `write_wordings` in `crates/core/src/api.rs` (`Operation`), `crates/server/src/ops.rs` and `crates/server/src/routes.rs`; rules in a blocking task without the generation permit; one analysis is one job in `crates/server/src/worker.rs` (R8; data-model.md §1 CheckRequest.text, §1 CheckRequest.parts)
- [X] T059 [P] [US6] Both operations in `crates/remote/src/backend.rs`
- [X] T060 [P] [US6] Both operations with JSON Schema output in `crates/server/src/ollama.rs`, with tests in `crates/server/tests/ollama.rs` (R4)
- [X] T061 [US6] `check_text` and `suggest_wordings` in `crates/server/src/mcp.rs` (contracts/mcp-tools.md)
- [X] T062 [US6] Server use and fallback messages in `crates/cli/src/cmd/write.rs` (FR-036)
- [X] T063 [US6] The two operations in `docs/api.md` with examples in the tested format (FR-033)

**Checkpoint**: the GUI (004) has its contract.

---

## Phase 9: Polish & Cross-Cutting

- [X] T064 Overlapping sections in reports, in `crates/core/src/write/prompt.rs` and `crates/core/src/write/analyze.rs`, measured on the report texts; if more than 20 % get a false finding, remove it and amend FR-017 in `specs/008-writing-assistant/spec.md` (R4 Open)
- [X] T065 [P] `docs/cli.md`, `docs/server.md`, `docs/architecture.md`, `README.md` and `docs/roadmap.md`: the new commands, what the model part can and cannot do, that a dismissal can be tested by guessing (R6)
- [X] T066 [P] A writing step that checks only the structure of the report in `.github/workflows/llm-smoke.yml` (constitution V)
- [X] T067 Evaluation of `gemma-4-e2b-q4km` and `qwen3.5-4b-q4km` with the final version; figures in `specs/008-writing-assistant/research.md`
- [X] T068 Run all of `specs/008-writing-assistant/quickstart.md`, including the four commands of §1 (fmt, clippy, tests, build without `local`), and note the results there
- [ ] T069 Maintainer: rate the wordings of 30 findings (SC-006) and use the check on own emails for two weeks (SC-009); corrections become new tasks in `specs/008-writing-assistant/tasks.md` or changed defaults. Not needed before the merge. Rated 2026-12-16: 27 of 30 (SC-006 met); the two weeks are open

---

## Dependencies & Execution Order

- **Setup → Foundational**: block everything.
- **US1 (Phase 3)**: needs Phase 2. T016 before T017–T022; T023 after them; T024 before T013 can pass.
- **US2 (Phase 4)**: needs US1 (`check_rules`, `write check`, the evaluation set). T036 before T037;
  **T038 is a gate for US3**.
- **US3 (Phase 5)**: needs T031–T033.
- **US4 (Phase 6)**: needs US1; only the `w` answer in T050 needs US3.
- **US5 (Phase 7)**: needs US1 only.
- **US6 (Phase 8)**: needs US2 and US3.
- **Polish (Phase 9)**: after the stories.

### Within each story

Tests first (must fail), then core, then server and remote, then CLI, then the manual check.
Tasks that change the same file (`cmd/write.rs`, `tests/write.rs`) are done one after the other, also
when both are marked [P] against other files.

## Parallel Examples

```text
# Phase 2 tests:  T003 text.rs   T004 settings.rs   T005 tests/userdata.rs
# US1 rules after T016:  T017 sentences   T018 words   T019 passive   T020 structure   T021 consistency, lists   T022 spelling
# US2 tests:  T027 prompt.rs   T028 then T029 write_analyze.rs   T030 cli write.rs
# US3 tests:  T039 write_wording.rs   T040 cli write.rs
# US4:  T044 write_review.rs   T045 write_marks.rs   T046 cli write_review.rs;  then T047 + T048
# US5:  T051, then T052 (no parallel work)
# US6 after T058:  T059 remote   T060 Ollama
```

## Implementation Strategy

1. **MVP**: Phases 1–3. The instant check, without a model.
2. **US2**: the model part, with the gate T038.
3. **US3 + US4**: wordings and review. From here the maintainer can test real use.
4. **US5, US6**: settings, server and MCP.
5. Polish, then the pull request. Findings from the maintainer's use (T069) come back as corrections.
