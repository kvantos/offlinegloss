# Implementation Plan: Text Structure

**Branch**: `011-text-structure` | **Date**: 2026-12-26 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/011-text-structure/spec.md`

## Summary

A new core module `structure` divides any text into sentences and paragraphs, repairs raw OCR text
and proposes paragraph breaks, in English, Russian and Chinese, without a model. The writing check
of 008 and 010 is moved onto it: texts without headings are read by paragraph, findings name their
paragraph, and the existing finding about overlong paragraphs says where to break, gets a word limit for texts that are
not emails, and also works in Russian and Chinese. What the module knows about a language is one value per
language. New: `offlinegloss text structure|repair|breaks`, three API paths and three MCP tools.
Measurements and decisions: [research.md](research.md).

## Technical Context

**Language/Version**: Rust stable, edition 2024, MSRV 1.88 (workspace).

**Primary Dependencies**: existing ones only.

**Storage**: none new (FR-021).

**Testing**: pure functions with made texts; a damage generator in the tests that breaks known texts
in the ways of real OCR and compares the repair with the original; a made-up language; scripted
engine for the check without headings; the recorded clients of 003 and 008. No model, network or
book text in CI. Model runs only in `eval`.

**Target Platform**: Linux and macOS CLI and server; core also builds for Android (005).

**Project Type**: Cargo workspace; library crates and CLI.

**Performance Goals**: structure, repair and breaks under 2 s for 100,000 characters (SC-008). The
prototype repairs 81,000 characters in 0.2 s.

**Constraints**: offline; no text in files or logs; additive API v1; English results of 008 and 010
unchanged, except that paragraphs of more than five sentences are no longer reported in documents of up
to 200 words per paragraph (FR-018); sentences of English texts divided exactly as today, because dismissed findings are
recognised by their sentence.

**Scale/Scope**: 1 new core module with 6 parts and 3 languages; 1 new CLI command with 3
subcommands; 2 new options; 3 API paths; 3 MCP tools.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-checked after Phase 1 design.*

| Principle | Check | Result |
|---|---|---|
| I. Privacy & Offline First | no network, nothing stored or logged; the privacy test covers the new paths; the OCR book stays outside the repository | PASS |
| II. UI-Independent Core | everything in `core::structure`; CLI, server and MCP only show results | PASS |
| III. Graceful Degradation | all of it works without a model and without dictionaries; with dictionaries hyphens are judged better (R3) | PASS |
| IV. Stable Server Contract | new paths, optional fields, new feature names; nothing removed; examples in `docs/api.md` tested | PASS |
| V. Deterministic Testing | pure functions; the damage generator uses fixed seeds | PASS |
| VI. Simplicity | no crate, dependency or plug-in system; languages are compiled-in values. A list of languages is passed to the functions instead of a global one, which FR-024 needs for its test | PASS |

**Post-design re-check (after Phase 1)**: PASS. No entry in Complexity Tracking.

## Spec changes from research (agreed by the maintainer on 2026-12-27, now in the spec)

1. **FR-018, SC-009 — overlong paragraphs.** The spec missed that 008 already reports paragraphs of
   more than 5 sentences, a limit from the maintainer's notes with its own setting. Now: extend
   this rule (where to break; Russian and Chinese) instead of adding a second one with another limit.
   SC-009 is measured on work texts, not on encyclopedia articles (R6). Later the same day the
   maintainer limited the five sentences to emails; other texts get the usual 200 words.
2. **SC-006 — quality of proposed breaks.** The target of 60 % within one sentence is reached by evenly
   spaced breaks too. Now: at least 35 % exactly at an original break, and at least 1.4 times as
   many as evenly spaced ones (measured: 42–56 %, 1.55–1.7 times; R5).
3. **FR-009 — picture captions.** A caption in the middle of a sentence is moved behind the paragraph.
   Words stay the same, but their order changes, so it is always marked doubtful and can be refused
   (R4).
4. **SC-005 — where paragraphs start.** Reached when blank lines or indents survived the OCR (97–99 %
   right). Without them about 12–16 % of the starts cannot be seen. Now: say so in the criterion
   (R1).

## Project Structure

### Documentation (this feature)

```text
specs/011-text-structure/
├── spec.md
├── plan.md
├── research.md          # M1, R1–R10
├── data-model.md
├── quickstart.md
├── contracts/           # cli.md, http-api.md, mcp-tools.md
└── tasks.md             # /speckit-tasks
```

### Source Code (repository root)

```text
crates/core/src/
├── structure/               # NEW; uses neither write nor llm
│   ├── mod.rs               # Structure: headings, paragraphs, sentences; requests and results
│   ├── lang/mod.rs          # Language, Languages, recognition of a paragraph's language
│   ├── lang/{en,ru,zh}.rs   # one value per language, with its words in a .json file
│   ├── format.rs            # plain, Markdown, Org: one role per line
│   ├── sentences.rs         # moved from write/text.rs, per language
│   ├── paragraphs.rs        # paragraphs, numbers, choice, assumed ones
│   ├── repair.rs            # changes, applying them, "looks raw"
│   └── breaks.rs            # break proposals and their reasons
├── write/
│   ├── text.rs              # Document built from structure; email parts and figures stay here
│   ├── parts.rs             # parts and pairs from paragraphs where headings are missing
│   ├── long.rs, analyze.rs  # findings name their paragraph; repeats without headings
│   ├── profile.rs           # paragraph_words; 0 = no limit
│   ├── rules/sentences.rs   # long_paragraph with both limits and breaks
│   ├── review.rs            # accepting a break
│   ├── mod.rs               # format, paragraphs, language of a check
│   └── eval.rs              # long texts also without headings
├── api.rs, backend.rs       # new types, operations, features
crates/server/src/           # routes.rs, ops.rs, mcp.rs
crates/remote/src/backend.rs # new fields; message for older servers
crates/cli/src/cmd/          # text.rs (NEW), write/mod.rs, write/review.rs
crates/core/tests/           # structure_*.rs, damage.rs (generator)
docs/api.md, docs/cli.md, README.md, docs/roadmap.md
```

**Structure Decision**: one new core module; the dependency goes one way, `write` → `structure`. A
test fails when a file under `structure/` names `write` or `llm`.

## Design notes

- **Line roles first**: `format.rs` gives every line a role. Sentences, repair and breaks work on
  roles, so a new format changes one file and Org and Markdown cannot behave differently (SC-013).
- **Repair is a list of changes** built once; the text is made from the changes that were not
  refused. Dictionaries come in as a function "is this a known word", so the module does not know
  the dictionary code.
- **With headings nothing changes** in the AI check: sections up to `TONE_PART_CHARS` are read as in
  010. Where a section is longer, or there is none, groups of paragraphs take its place, numbered in
  what the model reads (R8). The numbers never appear in findings or in the user's text.
- **No model for breaks**: it is not clearly better and takes 21 s per block (R5), so there is no
  `--ai` for them.
- **The made-up language** is a value in a test file with its own end mark, common words and hyphen
  rule; all functions run on it (SC-011).
- **Old servers**: the client looks at `info.features` and shows the message of 010.

## Phases (for /speckit-tasks)

1. **Foundation**: `structure` with languages, formats, sentences and paragraphs; `Document` built
   on it. Gate: every test of 008 and 010 passes unchanged, and the sentences of all evaluation
   texts are the same as before.
2. **US1 (P1)**: `text structure`, `--paragraph`, findings with paragraphs, parts and repeats
   without headings, Org in the check.
3. **US2 (P1)**: repair with the damage generator, `text repair`, the "looks raw" line.
4. **US3 (P2)**: breaks with reasons, `text breaks`, solid blocks in the check.
5. **US4 (P2)**: `long_paragraph` with its two limits and breaks, in three languages; accepting in the review.
6. **API and MCP** for all of it, then documentation, evaluation with the model, quickstart.

## Risks

| Risk | Handling |
|---|---|
| Moving the sentences changes English results | the gate of phase 1 compares old and new on all evaluation texts |
| Rules were tuned on the texts they were measured with | the tests use other texts and seeds; the figures are measured again at the end (R1) |
| Real OCR has more kinds of damage than the generator | the maintainer's book is measured locally; doubtful lines stay in the text |
| Without headings a late main message is not found (0 of 3) | shown as uncertain; measured separately in the evaluation (R8) |
| A new topic told in the same words is missed | breaks are proposals only; documented as a limit |
| Ukrainian or Bulgarian taken for Russian | letters rule out Ukrainian and Belarusian; Bulgarian and Serbian without such letters are a known limit (R7) |

## Complexity Tracking

No violations.
