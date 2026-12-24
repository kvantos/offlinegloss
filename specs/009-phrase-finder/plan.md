# Implementation Plan: Phrase Finder

**Branch**: `009-phrase-finder` | **Date**: 2026-12-18 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/009-phrase-finder/spec.md`

## Summary

`offlinegloss phrase` finds other ways to say a word or an idea. Synonyms come from a new catalog
item, `oewn-en`: Open English WordNet's synonym groups, built by `dictbuild` into the existing
`.ogdict` format, with Wiktionary's inflected forms and register marks added. A phrase bank of
16 functions written from the maintainer's notes is part of the program. Both are instant and need
no model. On request, the model the user has for explanations gives phrasings, idioms, phrasal
verbs and sayings for an idea, or replacements for one word in a sentence. Core checks every answer:
the shape of a phrasal verb, a sentence that changed outside the marked word, and whether an
installed English dictionary knows the idiom or saying. The same search is added to API v1 and
MCP. Details: [research.md](research.md).

## Technical Context

**Language/Version**: Rust stable, edition 2024, MSRV 1.88 (workspace).

**Primary Dependencies**: existing ones in the app. `dictbuild` gains `quick-xml` (pure Rust) to
read WordNet's WN-LMF XML (R2); it is a build-tool dependency and is not shipped in the app.

**Storage**: `oewn-en.ogdict` (catalog download, format version 1 with additive fields, R2);
phrase bank as JSON compiled into core. Queries are never stored. No `user.db` migration.

**Testing**: thesaurus lookups against a small fixture `.ogdict` built in tests; phrase bank
validation (every phrase has register and example); prompt snapshots; recorded spike answers as
`ScriptedEngine` fixtures for the answer checks, CLI, server and MCP; contract and compatibility
tests of 003 and 008 extended. No model or network in CI.

**Target Platform**: Linux and macOS CLI and server; core also builds for Android (005).

**Project Type**: Cargo workspace; library crates, CLI, and the `dictbuild` tool.

**Performance Goals**: offline results under 0.5 s; model part under 40 s for an idea and under
15 s for a replacement with Gemma 4 E2B on the reference laptop (spike S1: medians in research).

**Constraints**: offline; no query in files or logs; additive API and catalog; offline results
before the model part; every model request cancellable.

**Scale/Scope**: 1 catalog item (~136,000 entries), 16 bank functions (~150 phrases), 2 model
requests, 1 CLI command, 1 API operation (2 paths), 1 MCP tool, 60 evaluation items.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-checked after Phase 1 design.*

| Principle | Check | Result |
|---|---|---|
| I. Privacy & Offline First | synonyms and bank on the device; thesaurus downloaded with sha256 like dictionaries, never bundled; model part only to a configured server; queries not in history, database or logs | PASS |
| II. UI-Independent Core | lookup, bank, prompts and answer checks in `core::phrase`; CLI before the GUI | PASS |
| III. Graceful Degradation | phrase bank always works; without thesaurus a clear install hint; without model, offline results plus a message; loading, memory check and cancelling as in 002 | PASS |
| IV. Stable Server Contract | one new operation with two paths; one new stream event type; nothing changed; examples in `docs/api.md` tested | PASS |
| V. Deterministic Testing | offline lookups and answer checks are pure functions over fixtures; real models only in `eval` | PASS |
| VI. Simplicity | no new crate in the app (only `quick-xml` in the build tool); thesaurus reuses `.ogdict`, catalog, install and form keys (no new format); one optional catalog field; WordNet parsing only in `dictbuild` | PASS |

The thesaurus is CC BY-SA 4.0 data hosted as a release asset with attribution, like the
dictionaries (constitution: data keeps its own license).

**Post-design re-check (after Phase 1)**: PASS. No entry in Complexity Tracking.

## Project Structure

### Documentation (this feature)

```text
specs/009-phrase-finder/
├── spec.md
├── plan.md
├── research.md          # S1 (spike), R1–R9
├── spike/               # prompts, model answers and scores of the spike
├── data-model.md
├── quickstart.md
├── contracts/           # cli.md, http-api.md, mcp-tools.md, catalog.md
└── tasks.md             # /speckit-tasks
```

### Source Code (repository root)

```text
crates/core/src/
├── phrase/
│   ├── mod.rs           # PhraseQuery, PhraseResult, Group, Result, Kind, Register; search_offline()
│   ├── thesaurus.rs     # find installed thesaurus, resolve forms, groups by sense, ordering (R3)
│   ├── bank.rs          # phrase bank load and matching (R6); en/bank.json
│   ├── prompt.rs        # `ideas` and `replace` requests, grammars, PHRASE_PROMPT_VERSION (R4)
│   ├── checks.rs        # answer checks and confirmation against dictionaries (R4, R5)
│   ├── eval.rs          # evaluation set and report; eval_phrase_v1.json
│   └── en/              # bank.json, particles and placeholder words
├── dict/                # Sense.synonyms, Meta.kind, catalog item kind; lookup/spelling skip thesauri
├── api.rs, backend.rs, backend/local.rs   # Operation::Phrase, PhrasesEvent, Backend::phrase_model
crates/remote/src/backend.rs  # phrase_model over /v1/phrase
crates/server/src/            # routes, ops, worker job, Ollama, MCP tool find_phrases
crates/cli/src/cmd/phrase.rs  # the command
crates/cli/src/cmd/eval.rs    # --only phrase
tools/dictbuild/              # oewn source (WN-LMF), thesaurus builder, sources.toml entry
docs/api.md, docs/cli.md, docs/server.md, README.md, docs/roadmap.md
```

**Structure Decision**: one new core module; the other crates and `dictbuild` get additions to
existing files.

## Phases (for /speckit-tasks)

1. **Foundation**: `Sense.synonyms`, `Meta.kind`, catalog `kind`; lookup and spelling skip
   thesauri; phrase types; test fixture thesaurus.
2. **Data**: `dictbuild` builds `oewn-en` (R2, R3); size, build time and the 30-word coverage
   measured; published in a `dicts-YYYYMMDD` release and the catalog.
3. **US1 + US2 (P1)**: thesaurus search, phrase bank, `phrase` without `--ai`. Useful on its own.
4. **US3 + US4 (P2)**: prompts, answer checks, confirmation, `Backend::phrase_model`, `--ai`,
   `--in`; evaluation set, eval run, rating sheet.
5. **US5 (P3)**: API, remote client, Ollama, MCP, compatibility tests.
6. **Polish**: docs, quickstart run, roadmap.

## Risks

| Risk | Handling |
|---|---|
| The model makes up sayings and gives wrong meanings (S1) | sayings asked only with a strict definition and kept only when a dictionary confirms them (R4); idioms not confirmed are marked; the rating in SC-005 decides whether unconfirmed idioms are shown at all |
| WordNet synonyms are too literary or too few for writing words | senses in WordNet order, `--all` for the rest; model replacements in a sentence (US4) for the words that matter; coverage measured on 30 words in phase 2 |
| Register is unknown for most synonyms | shown as unknown rather than guessed (spec assumption); register comes from the model in US3/US4 |
| Thesaurus confuses older builds | an older build sees an English–English dictionary of definitions; harmless (contracts/catalog.md) |

## Complexity Tracking

No violations.
