---

description: "Task list for feature 009 — Phrase Finder"
---

# Tasks: Phrase Finder — Other Ways to Say Something

**Input**: Design documents from `specs/009-phrase-finder/`

**Prerequisites**: [plan.md](plan.md), [spec.md](spec.md), [research.md](research.md),
[data-model.md](data-model.md), [contracts/cli.md](contracts/cli.md),
[contracts/http-api.md](contracts/http-api.md), [contracts/mcp-tools.md](contracts/mcp-tools.md),
[contracts/catalog.md](contracts/catalog.md), [quickstart.md](quickstart.md)

**Tests**: INCLUDED. Constitution V: no real model, no network and no real thesaurus in CI. Write
each story's tests first and confirm they fail before implementing.

**Organization**: by user story, in priority order. US1 + US2 alone are a usable tool without any
model.

**Citations**: `data-model.md §1 PhraseQuery.x` = input; `§2 PhraseResult.x`, `§2 Group.x`,
`§2 Result.x` = results; `§3` = thesaurus data (`Sense.synonyms`, `Meta.kind`); `§4 Function.x`,
`§4 BankPhrase.x` = phrase bank; `§5` = model requests; `§6` = evaluation set. `R1`–`R9` and `S1`
are sections of research.md. "Design inputs" is `docs/writing-assistant-inputs.md`.

**Spike material**: `spike/run2.py` has the final `ideas` prompt and schema, `spike/run.py` the
`replace` prompt; `spike/answers-e2b-v1.jsonl` and `spike/answers-e2b-v2.jsonl` hold real Gemma 4 E2B
answers; `spike/score.py` the confirmation lookup that R5 is based on.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependency on incomplete tasks)
- **[Story]**: US1–US5 map to the user stories in spec.md

---

## Phase 1: Setup

- [X] T001 Create the module skeleton `crates/core/src/phrase/` (`mod.rs`, `thesaurus.rs`, `bank.rs`, `prompt.rs`, `checks.rs`, `eval.rs`, `en/mod.rs`) and export it from `crates/core/src/lib.rs`; no new dependency in any app crate (plan, constitution VI)
- [X] T002 [P] Copy the spike answers to `crates/core/tests/fixtures/phrase/` (`answers-e2b-v1.jsonl`, `answers-e2b-v2.jsonl`) as test fixtures, from `specs/009-phrase-finder/spike/` (constitution V)
- [X] T003 [P] Add `quick-xml` to `tools/dictbuild/Cargo.toml` only (and the workspace dependency table in `Cargo.toml` if the workspace pins versions there); add the `oewn` source (format `wnlmf`, URL of the 2026-edition `english-wordnet-2026.xml.gz`) to `tools/dictbuild/sources.toml` and the `Format` enum in `tools/dictbuild/src/sources.rs` (R1, R2)

---

## Phase 2: Foundational (blocking)

### Tests (write first)

- [X] T004 [P] Format tests in `crates/core/tests/ogdict.rs`: a sense with `synonyms` round-trips; a body written without `synonyms` still reads (empty list); `meta.kind` absent reads as `dictionary`, `thesaurus` reads back (data-model.md §3 Sense.synonyms, §3 Meta.kind)
- [X] T005 [P] Catalog tests in `crates/core/tests/catalog.rs`: an item without `kind` is a dictionary; `kind: "thesaurus"` parses; an unknown `kind` value reads as "other" and `dict catalog` hides it (forward compatible; contracts/catalog.md); the catalog format stays 1 (contracts/catalog.md)
- [X] T006 [P] Exclusion tests in `crates/core/tests/lookup.rs` and `crates/core/tests/write_spelling.rs`: with a thesaurus and an English dictionary installed, `lookup` returns no hit from the thesaurus and spelling uses only the dictionary (data-model.md §3 Meta.kind)

### Implementation

- [X] T007 `Synonym { w, r, l }` and `Sense.synonyms` (serde default, skipped when empty) in `crates/core/src/dict/mod.rs` (data-model.md §3 Sense.synonyms)
- [X] T008 `kind` in `MetaInput` and the stored meta of `crates/core/src/dict/ogdict.rs`, `dictionary` when absent; format version stays 1 (data-model.md §3 Meta.kind)
- [X] T009 [P] Optional `kind` on `CatalogItem` in `crates/core/src/dict/catalog.rs`: the installed kind is read from the file's own meta, so `install.rs` needs no change (contracts/catalog.md)
- [X] T010 `registry::open_enabled` gains a kind filter in `crates/core/src/dict/registry.rs`; `lookup`/`suggest` callers and `Speller::open` in `crates/core/src/write/rules/spelling.rs` ask for `dictionary` only; `dict list` and `dict info` show the kind in `crates/cli/src/cmd/dict.rs` (data-model.md §3 Meta.kind)
- [X] T011 Result and query types in `crates/core/src/phrase/mod.rs`, with serde names equal to the wire shapes: `PhraseQuery`, `PhraseResult`, `Group`, `PhraseItem` (the Result entity), `Kind`, `Register`, `Source`, `Part`, plus query validation (data-model.md §1 PhraseQuery.query, §1 PhraseQuery.sentence, §1 PhraseQuery.kinds, §1 PhraseQuery.register, §1 PhraseQuery.parts, §1 PhraseQuery.model, §1 PhraseQuery.all; §2 PhraseResult.query, §2 PhraseResult.base_form, §2 PhraseResult.groups, §2 PhraseResult.hidden, §2 PhraseResult.skipped, §2 PhraseResult.model; §2 Group.kind, §2 Group.pos, §2 Group.meaning, §2 Group.function, §2 Group.results; §2 Result.text, §2 Result.meaning, §2 Result.register, §2 Result.labels, §2 Result.example, §2 Result.source, §2 Result.confirmed, §2 Result.level, §2 Result.sentence; contracts/http-api.md)
- [X] T012 [P] Fixture thesaurus `fixture_thesaurus_en` in `crates/core/src/test_util.rs`, installed by `install_phrase_fixtures` (not `install_all_fixtures`, so earlier tests keep their dictionaries): about 20 entries incl. "issue" (noun and verb senses, forms "issues"/"issued"), "however", "look into", "help", "address", one informal, one dated and one offensive synonym, more than 5 senses for one word; also add idiom entries ("see eye to eye", "from scratch", "turn down", "no pain, no gain" as `phrase`) with `idiomatic`/`informal` tags to `fixture_en` for confirmation tests (R5)

**Checkpoint**: full CI green; `lookup` and `write check` behave exactly as before.

---

## Phase 3: User Story 1 — Find synonyms for a word, offline (P1) 🎯 MVP

**Goal**: `offlinegloss phrase <word>` shows synonyms grouped by sense from the installed thesaurus,
instantly and without a model.

**Independent test**: networking off, no model, fixture thesaurus installed: look up five words
and an inflected form; compare with the fixture (quickstart §3).

### Tests (write first)

- [X] T013 [P] [US1] Thesaurus search tests in `crates/core/tests/phrase_thesaurus.rs` on the fixture: groups by sense with `pos` and `meaning`; "issued" gives the groups of "issue" and `base_form`; "look into" gives its own entry; within a group the order unknown/neutral/formal, informal, then dated and offensive only with `all`; at most 5 senses per word class, the rest counted in `hidden`; the query word never appears as a result; unknown word gives no groups; no thesaurus installed gives `skipped` (data-model.md §2 PhraseResult.base_form, §2 PhraseResult.hidden, §2 PhraseResult.skipped, §2 Group.pos, §2 Group.meaning, §2 Result.register, §2 Result.labels; R3)
- [X] T014 [P] [US1] Builder tests in `tools/dictbuild/src/oewn.rs` (unit tests on a small WN-LMF string and a few wiktextract lines): one entry per lemma and word class; senses in WordNet order with definition, examples and the other lemmas as synonyms; WordNet `Form` → variant key; Wiktionary forms → form keys of the same word class; register only when all current senses agree; colloquialism/derogation/archaism marks; `meta.kind = thesaurus`; two builds byte-identical (R2, R3; data-model.md §3 Sense.synonyms)
- [X] T015 [P] [US1] CLI tests in `crates/cli/tests/phrase.rs` (fixtures, no model): human output of contracts/cli.md for a word; "Showing results for" on stderr for a form; `--json` equals the HTTP shape; no thesaurus → install hint on stderr and exit 0; empty query, 201 characters, or Cyrillic/Han query → exit 2 with the messages of contracts/cli.md; the history is unchanged after a search (FR-016; data-model.md §1 PhraseQuery.query)

### Implementation

- [X] T016 [US1] WN-LMF reader in `tools/dictbuild/src/oewn.rs`: lexical entries, senses, synsets (definition, examples), `Form`, and `exemplifies` usage marks, streaming with `quick-xml` (R2)
- [X] T017 [US1] Thesaurus builder in `tools/dictbuild/src/oewn.rs` and wiring in `tools/dictbuild/src/main.rs`: reads the pinned `oewn` and `wikt-en-english` sources, writes `oewn-en.ogdict` with synonyms, register marks and form keys; catalog entry `oewn-en` with `kind = "thesaurus"`, license and attribution of contracts/catalog.md in `tools/dictbuild/sources.toml`; `publish` writes `kind` into `catalog.json` (R1–R3)
- [X] T018 [US1] Thesaurus search in `crates/core/src/phrase/thesaurus.rs`: open enabled dictionaries of kind `thesaurus`, normalize the query as in 001, resolve headword/variant/form, build synonym groups with ordering, cut and `hidden` (R3; data-model.md §2 Group.results, §2 Result.source)
- [X] T019 [US1] `search_offline(query, …)` in `crates/core/src/phrase/mod.rs`: validates the query (length, language as in 001), runs the thesaurus, fills `skipped`; never writes history or logs the query (data-model.md §1 PhraseQuery.query, §1 PhraseQuery.kinds, §1 PhraseQuery.all; FR-016)
- [X] T020 [US1] `phrase` command in `crates/cli/src/cmd/phrase.rs`, registered in `crates/cli/src/cmd/mod.rs`: `<QUERY>`, `--kind`, `--all`, `--json`; human output and notes per contracts/cli.md; "Phrases and idioms need the model: add --ai" hint
- [X] T021 [US1] Build `oewn-en` for real (`dictbuild pin oewn`, `build --only oewn-en --check-reproducible`), install it locally, and record in research.md R2: entries, installed and compressed size, build time, and how many of the 30 words of data-model.md §6 have synonyms (SC-002); time `phrase issue` (SC-001)
- [X] T022 [US1] Maintainer: publish `oewn-en` in a `dicts-YYYYMMDD` release with its source mirror and update `dicts-latest/catalog.json`, per `tools/dictbuild/README.md` Release procedure

**Checkpoint**: synonyms work offline on a fresh install after `dict install oewn-en`.

---

## Phase 4: User Story 2 — Pick a phrase for what the sentence has to do (P1)

**Goal**: the built-in phrase bank by function, with register, example and politeness order.

**Independent test**: list the functions; ask for each; "request" is ordered 1–4 (quickstart §3).

### Tests (write first)

- [X] T023 [P] [US2] Bank tests in `crates/core/tests/phrase_bank.rs`: the shipped `bank.json` parses; ids unique; at least the 16 functions of data-model.md §4; every function has ≥ 4 phrases, every phrase a meaning, register and example; `request` phrases have levels 1–4 in order and no other function has levels; matching by id, alias, a word inside a phrase ("however" → `contrast`), edit distance ≤ 2 only for queries of ≥ 5 characters ("contrasting" ok, "thx" not) (data-model.md §4 Function.id, §4 Function.aliases, §4 Function.phrases, §4 BankPhrase.register, §4 BankPhrase.example, §4 BankPhrase.level; R6)
- [X] T024 [P] [US2] CLI tests in `crates/cli/tests/phrase.rs`: `--functions` lists id, description and count; `phrase request` shows numbered levels; `phrase however` shows the `contrast` group and the synonyms; `phrase thanks` names the function it chose; bank results appear without a thesaurus

### Implementation

- [X] T025 [P] [US2] Write `crates/core/src/phrase/en/bank.json`: 16 functions with 6–12 phrases each, written from design inputs §7 and general usage, never quoting the maintainer's private notes (FR-023; data-model.md §4 Function.name, §4 Function.description, §4 BankPhrase.text, §4 BankPhrase.meaning)
- [X] T026 [US2] Bank loading and matching in `crates/core/src/phrase/bank.rs` (compiled in with `include_str!`), with a small edit-distance function (R6)
- [X] T027 [US2] Add bank groups to `search_offline` in `crates/core/src/phrase/mod.rs` after the synonym groups; `kinds` filter applies (data-model.md §2 Group.function, §2 Result.level; §2 PhraseResult.groups ordering)
- [X] T028 [US2] `--functions` and bank output in `crates/cli/src/cmd/phrase.rs` per contracts/cli.md
- [X] T029 [US2] Maintainer review of `bank.json` against their notes (R6); corrections committed before merge

**Checkpoint**: US1 + US2 = MVP. `phrase` is useful daily with no model.

---

## Phase 5: User Story 3 — Find other ways to say an idea (P2)

**Goal**: `--ai` adds phrasings, idioms, phrasal verbs and sayings from the model, checked by core.

**Independent test**: with the scripted engine, ask for an idea and check groups, marks and
dropped results; with Gemma 4 E2B, run the ideas of the evaluation set (quickstart §4).

### Tests (write first)

- [X] T030 [P] [US3] Prompt snapshots in `crates/core/src/phrase/prompt.rs`: the `ideas` request for all kinds, for idioms only (other kinds absent from prompt and grammar), with a register; the idea is quoted as data (data-model.md §5; R4)
- [X] T031 [P] [US3] Answer-check tests in `crates/core/tests/phrase_checks.rs` on the recorded spike answers and the fixture dictionary: duplicates and the query dropped; missing meaning/example dropped; phrasal verbs of the wrong shape relabelled (idiomatic → idiom, else phrasing); "turn down an offer" kept and confirmed by "turn down"; possessives ("work my fingers to the bone") and shorter runs ("start from scratch" → "from scratch") confirm; unconfirmed sayings dropped; dictionary register wins; register filter; nothing confirmed without an English dictionary (data-model.md §2 Result.confirmed, §2 Result.register; checks 1–6; R4, R5)
- [X] T032 [P] [US3] Backend tests in `crates/core/tests/phrase_model.rs` with `ScriptedEngine`: `meta` and `status` events; an unreadable answer gives an error the caller can show after the offline results; cancelling returns at once; a translation-only model is refused (FR-015)
- [X] T033 [P] [US3] CLI tests in `crates/cli/tests/phrase.rs` with the scripted engine: offline groups printed before the model groups; `(AI)` and `(not confirmed)` as text; `--kind idiom` implies `--ai`; `--register formal` shows no informal result; model options without `--ai` exit 2; no model → offline results then the message of contracts/cli.md; on a non-terminal no `[y/N]` question

### Implementation

- [X] T034 [US3] `ideas` request in `crates/core/src/phrase/prompt.rs` from `spike/run2.py`: system text, worked example with two per kind, GBNF grammar limited to the asked kinds, `PHRASE_PROMPT_VERSION` (data-model.md §5; R4)
- [X] T035 [US3] Answer checks and confirmation in `crates/core/src/phrase/checks.rs`: checks 1–6 of data-model.md §2, lookups in enabled dictionaries of kind `dictionary` with the normalizations of R5; particle and placeholder lists in `crates/core/src/phrase/en/mod.rs`
- [X] T036 [US3] `Backend::phrase_model` in `crates/core/src/backend.rs` and `LocalBackend` in `crates/core/src/backend/local.rs`: chooses the explanation model, memory check, loading progress, cancel, as `write_wordings` does; returns groups and `ModelRun` (data-model.md §2 PhraseResult.model; FR-015; R7)
- [X] T037 [US3] `--ai`, `--register`, `--model`, `--force-load`, `--threads`, `--local` in `crates/cli/src/cmd/phrase.rs`; the `[y/N]` question on a terminal when nothing was found offline (FR-011); Ctrl-C keeps the offline results

**Checkpoint**: ideas work with a local model; every answer goes through the checks.

---

## Phase 6: User Story 4 — Replace a word that does not fit this sentence (P2)

**Goal**: `--in "<sentence>"` gives replacements that fit the sentence and change only that word.

**Independent test**: five sentences with a marked word; only the marked word changes (quickstart §4).

### Tests (write first)

- [X] T038 [P] [US4] Tests in `crates/core/tests/phrase_checks.rs` and `crates/core/src/phrase/prompt.rs`: `replace` prompt snapshot; a result whose sentence differs outside the marked span is dropped, also after normalizing spaces and quotes; at most 8 kept; the word not in the sentence and a sentence over 500 characters are `invalid_input`; offline fallback picks the word class from simple cues ("to"/modal → verb, article/possessive → noun) and shows all classes otherwise, with the "fit not checked" note (data-model.md §1 PhraseQuery.sentence, §2 Result.sentence; check 3)
- [X] T039 [P] [US4] CLI tests in `crates/cli/tests/phrase.rs`: `--in` output per contracts/cli.md; `--in` without the word exits 2

### Implementation

- [X] T040 [US4] `replace` request in `crates/core/src/phrase/prompt.rs` from `spike/run.py` (data-model.md §5)
- [X] T041 [US4] Replacement check and word-class cue in `crates/core/src/phrase/checks.rs` and `crates/core/src/phrase/thesaurus.rs`
- [X] T042 [US4] `--in` in `crates/cli/src/cmd/phrase.rs`, through `Backend::phrase_model`

### Evaluation (covers US3 and US4)

- [X] T043 [US4] Evaluation set `crates/core/src/phrase/eval_phrase_v1.json` (30 words, 20 ideas with the 8 held out of S1 marked, 10 sentences with 4 held out) and the report in `crates/core/src/phrase/eval.rs`: usable answers, median and maximum time, dropped and relabelled results by check, confirmed share, Markdown rating sheet (data-model.md §6; R9)
- [X] T044 [US4] `eval --only phrase` in `crates/cli/src/cmd/eval.rs`; tests in `crates/cli/tests/eval.rs` with the scripted engine
- [X] T045 [US4] Run `eval --only phrase` with Gemma 4 E2B (and E4B when it fits in memory); record figures in research.md as E1 (SC-003, SC-004); maintainer fills the rating sheet (SC-005, SC-006). If SC-005 fails because of unconfirmed idioms, decide whether to hide them (plan Risks)

**Checkpoint**: P2 stories done and measured.

---

## Phase 7: User Story 5 — Use the phrase finder from other apps and AI assistants (P3)

**Goal**: the same search over API v1 and MCP; the CLI uses a server for the model part only.

**Independent test**: CLI, HTTP and MCP give identical offline results; recorded 003 and 008
clients pass (quickstart §5).

### Tests (write first)

- [X] T046 [P] [US5] Route tests in `crates/server/tests/routes.rs` and `crates/server/tests/stream.rs`: `POST /v1/phrase` offline answers while a generation runs; `parts: ["offline","model"]`; `["model"]` alone and a failing model (status 200 with `model.error` when offline was asked); `phrases` event first in a stream; `GET /v1/phrase/functions`; `info.operations` has `phrase`; `invalid_input` cases (contracts/http-api.md; data-model.md §1 PhraseQuery.parts)
- [X] T047 [P] [US5] `docs/api.md` examples for both paths, exercised by `crates/server/tests/api_doc.rs` (constitution IV)
- [X] T048 [P] [US5] Compatibility and MCP tests: recorded 003 and 008 clients unchanged in `crates/server/tests/compat.rs`; `find_phrases` listed and answering over stdio in `crates/cli/tests/mcp.rs` and over HTTP in `crates/server/tests/mcp_http.rs`; `ai: false` loads no model (contracts/mcp-tools.md)
- [X] T049 [P] [US5] Remote tests in `crates/cli/tests/server_client.rs`: with a server configured, offline groups from local data and model groups from the server; a server without `phrase` gives offline results and the message of contracts/cli.md (FR-021)

### Implementation

- [X] T050 [US5] `Operation::Phrase` (`phrase`, added to `ALL`), `PhrasesEvent` and the `phrases` `StreamEvent` variant, request and response types in `crates/core/src/api.rs` (contracts/http-api.md)
- [X] T051 [US5] Routes and handlers in `crates/server/src/routes.rs` and `crates/server/src/ops.rs`; offline part outside the worker queue, model part as a worker job in `crates/server/src/worker.rs` (FR-020; R7)
- [X] T052 [P] [US5] `phrase_model` for the Ollama engine in `crates/server/src/ollama.rs`, with `num_ctx` and the JSON schema of the two requests
- [X] T053 [P] [US5] `phrase_model` in the remote client `crates/remote/src/backend.rs` over `/v1/phrase` with `parts: ["model"]`
- [X] T054 [US5] MCP tool `find_phrases` in `crates/server/src/mcp.rs` (stdio and HTTP), description and hints of contracts/mcp-tools.md
- [X] T055 [US5] Server mode in `crates/cli/src/cmd/phrase.rs`: `--server`, `--token`, local offline data, operation check

**Checkpoint**: all stories done.

---

## Phase 8: Polish & Cross-Cutting Concerns

- [X] T056 [P] Privacy test in `crates/server/tests/privacy.rs` and `crates/cli/tests/phrase.rs`: after searches with distinctive queries and sentences, none appears in the data directory, `user.db` or the server log (SC-007; R8)
- [X] T057 [P] Docs: `docs/cli.md` (`phrase`), `docs/server.md` (MCP tool), `README.md` (phrase finder, thesaurus license and attribution), `tools/dictbuild/README.md` (the `oewn-en` row and source)
- [X] T058 Run quickstart.md §2–§5 and record the results under each section, as 008 did
- [X] T059 `docs/roadmap.md`: 009 status line; full CI gate (`cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cargo build -p offlinegloss-cli --no-default-features`)

---

## Phase 9: Follow-ups after the merge

From research.md "Follow-ups"; asked for by the maintainer on 2026-12-24.

- [X] T060 [P] A switched-off thesaurus is named with `dict enable`: `phrase::search_installed` in `crates/core/src/phrase/mod.rs`, used by `crates/cli/src/cmd/phrase.rs` and `crates/server/src/ops.rs`; tests in `crates/core/tests/phrase_thesaurus.rs` and `crates/cli/tests/phrase.rs`
- [X] T061 [P] Drop the query padded out (`padded`) in `crates/core/src/phrase/checks.rs`; tests in `crates/core/tests/phrase_checks.rs`
- [X] T062 `also`: further dictionary meanings of an expression, in `crates/core/src/phrase/checks.rs`, the CLI output and the MCP text; tests in `crates/core/tests/phrase_checks.rs`
- [X] T063 Eight more functions in `crates/core/src/phrase/en/bank.json`; a test for the rules of the notes in `crates/core/tests/phrase_bank.rs`
- [X] T064 [P] `docs/api.md`, `docs/cli.md`, `docs/roadmap.md`, contracts and data model
- [ ] T065 Maintainer: review the 70 new phrases, as in T029

---

## Dependencies & Execution Order

- **Setup (Phase 1)** → **Foundational (Phase 2)** → stories.
- **US1** needs Phase 2. T016–T017 (`dictbuild`) are independent of T018–T020 (core and CLI, which
  use the fixture thesaurus); T021 needs both; T022 needs T021.
- **US2** needs Phase 2 only; it can run in parallel with US1 (shared file: `phrase/mod.rs`,
  `cmd/phrase.rs` — merge carefully or do T027/T028 after T019/T020).
- **US3** needs US1's `search_offline` and CLI command (T019, T020).
- **US4** needs US3's backend method (T036). The evaluation (T043–T045) needs US3 and US4.
- **US5** needs US3 and US4 (the model part is what goes to the server).
- **Polish** last; T056 can start once US5's routes exist.

## Parallel Opportunities

- Phase 1: T002 and T003 together.
- Phase 2: tests T004–T006 together; then T009 and T012 next to T007/T008.
- US1: T013, T014, T015 together; T016–T017 (dictbuild) next to T018–T020 (core, CLI).
- US2: T023, T024, T025 together, also alongside US1's implementation.
- US3: T030–T033 together.
- US5: T046–T049 together; T052 and T053 together.

## Implementation Strategy

1. **MVP = US1 + US2**: synonyms and phrase bank offline. Stop and use it; publish `oewn-en`.
2. **US3 + US4**, then the evaluation (T045) and the maintainer's rating before going further: it
   decides whether unconfirmed idioms are shown.
3. **US5**, then Polish. Each phase ends with full CI green.
