# Implementation Plan: Writing Assistant

**Branch**: `008-writing-assistant` | **Date**: 2026-12-15 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/008-writing-assistant/spec.md`

## Summary

`offlinegloss write check` explains what could be better in an English text. Fixed rules in core give
instant, repeatable findings without a model. On request, the model the user already has for
explanations finds missing parts, judges the tone and corrects grammar. A spike showed how to make
small models reliable enough: they copy the words for each required part instead of listing what is
missing, and core checks every answer against the text. Wordings are offered for one finding at a
time; the user decides in a review, and no text is stored. The same operations are added to API v1
and MCP. Details: [research.md](research.md).

## Technical Context

**Language/Version**: Rust stable, edition 2024, MSRV 1.88 (workspace).

**Primary Dependencies**: existing ones only.

**Storage**: `config.toml` (`write.*`); `user.db` migration 4 (own words, dismissal marks, key).
Checked texts are never stored.

**Testing**: fixtures per rule; expected findings of the evaluation set; prompt snapshots; recorded
model answers from the spike; `ScriptedEngine` for CLI, server and MCP; contract and compatibility
tests of 003 extended. No model or network in CI.

**Target Platform**: Linux and macOS CLI and server; core also builds for Android (005).

**Project Type**: Cargo workspace; library crates and CLI.

**Performance Goals**: rules under 1 s for 1,000 words; model part under 70 s for a 200-word email
with Gemma 4 E2B on the reference laptop. Measured now: 65 s, or 58 s with the intent given (R5).

**Constraints**: offline; no text in files or logs; additive API; results as they arrive; every model
request cancellable.

**Scale/Scope**: 13 rule categories, 8 intents, 4 audiences, 4 kinds of model request, 5 CLI
commands, 2 API operations, 2 MCP tools, at least 40 evaluation texts.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-checked after Phase 1 design.*

| Principle | Check | Result |
|---|---|---|
| I. Privacy & Offline First | rules run on the device; the model part goes only to a configured server; no history, no text in the database or logs; dismissals are keyed hashes (R6) | PASS |
| II. UI-Independent Core | rules, prompts and checks in `core::write`; CLI before the GUI | PASS |
| III. Graceful Degradation | rule findings always appear, also without model, server or memory; loading, memory check and cancelling as in 002 | PASS |
| IV. Stable Server Contract | two new paths, nothing changed; examples in `docs/api.md` are tested; non-streaming first | PASS |
| V. Deterministic Testing | rules and answer checks are pure functions; real models only in `eval` | PASS |
| VI. Simplicity | no new crate or dependency; line-based review; small rule set | PASS |

**Post-design re-check (after Phase 1)**: PASS. No entry in Complexity Tracking.

## Project Structure

### Documentation (this feature)

```text
specs/008-writing-assistant/
├── spec.md
├── plan.md
├── research.md          # S1 (spike), R1–R10
├── spike-cases.json     # texts of the spike, seed of the evaluation set
├── spike/               # prompts and model answers of the spike
├── data-model.md
├── quickstart.md
├── contracts/           # cli.md, http-api.md, mcp-tools.md
└── tasks.md             # /speckit-tasks
```

### Source Code (repository root)

```text
crates/core/src/
├── write/
│   ├── mod.rs           # CheckRequest, CheckResult, Finding, Category; check_rules()
│   ├── text.rs          # blocks, sentences, words, positions
│   ├── rules/           # sentences, words, passive, structure, consistency, lists, spelling
│   ├── profile.rs       # limits, categories that are off
│   ├── intent.rs        # intents, parts, audiences
│   ├── prompt.rs        # the model requests with examples and grammars
│   ├── analyze.rs       # runs the requests, checks the answers (R4)
│   ├── wording.rs       # wordings for one finding (R7)
│   ├── review.rs        # working copy, applying changes
│   ├── eval.rs          # evaluation set and scoring; eval_write_v1.json
│   └── en/              # English lists, patterns, reasons (JSON)
├── api.rs, backend.rs, backend/local.rs   # two operations, Findings event
├── settings.rs          # write.*
└── userdata/            # migration 4; write_marks.rs (own words, dismissals)
crates/llama/src/engine.rs    # keep the common beginning of prompts (R5)
crates/remote/src/backend.rs  # the two operations
crates/server/src/            # routes, ops, worker jobs, Ollama, MCP tools
crates/cli/src/cmd/write.rs   # check, wordings, review, words, dismissed
crates/cli/src/cmd/eval.rs    # --only write
docs/api.md, docs/cli.md, docs/server.md, README.md, docs/roadmap.md
```

**Structure Decision**: one new core module; the other crates get additions to existing files.

## Phases (for /speckit-tasks)

1. **Foundation**: text model, finding types, profiles, settings, migration 4.
2. **US1 (P1)**: rules, English lists, spelling, summary, `write check`; evaluation texts with
   expected rule findings. Useful on its own.
3. **US2 (P1)**: intents, prompts, answer checks, `Backend::write_analyze`, `--ai`; writing
   evaluation; prompt reuse and timing (R5); held-out figures recorded.
4. **US3 + US4 (P2)**: wordings, review, dismissals, own words.
5. **US5 (P3)**: limits and categories in the settings and their tests.
6. **US6 (P3)**: API, remote client, Ollama, MCP, compatibility test.
7. **Polish**: overlap check for reports (R4, may be left out), docs, quickstart run.

## Risks

| Risk | Handling |
|---|---|
| The model part misses its time target | prompt reuse, results as they arrive; measured in phase 3 (R5) |
| Spike figures do not hold on more texts | 40 texts with a separate held-out part; SC-003 checked before US3 starts |
| Too many findings, ignored advice | limits and categories are adjustable; SC-009 after two weeks of use |

## Complexity Tracking

No violations.
