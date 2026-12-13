---

description: "Task list for feature 007 — More Model Choices"
---

# Tasks: More Model Choices (larger models, translation models, language rules)

**Input**: Design documents from `specs/007-model-choices/`

**Prerequisites**: [plan.md](plan.md), [spec.md](spec.md), [research.md](research.md),
[data-model.md](data-model.md), [contracts/cli.md](contracts/cli.md),
[contracts/models-catalog-v2.schema.json](contracts/models-catalog-v2.schema.json),
[quickstart.md](quickstart.md)

**Tests**: INCLUDED. Constitution principle V requires deterministic tests with no real model and
no network in CI: every story is tested with `ScriptedEngine` (with the new `Seq2Seq` rules),
catalog fixtures and simulated memory. Write each story's tests first and confirm they fail
before implementing.

**Organization**: Tasks are grouped by user story. Story order follows priority:
US1 (P1) → US2 (P2) → US4 (P2, builds on US2's roles) → US3 (P3).

**Citations**: `data-model.md §1 CatalogModel.<field>` = catalog format 2 fields; `§2` = tier,
suitability and speed class; `§3 config <section>.<key>` = `config.toml`; `§4` = registry
`meta`; `§5 EvalSummary.<field>` = summary JSON; `§6 <Type>` = core domain types.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependency on incomplete tasks)
- **[Story]**: US1–US4 map to the user stories in spec.md
- Paths are relative to the repository root (Cargo workspace, see plan.md "Source Code")

---

## Phase 1: Setup (Shared Infrastructure)

**Purpose**: catalog file and test hooks that every story needs

- [X] T001 Create `crates/core/src/llm/models-v2.json` (format 2) from the current `crates/core/src/llm/models.json`: `format: 2`, the three 002 models with `kind: "general"`, `prompt_format: "chat"`, `speed.cpu` / `ttft_ms.cpu` from the 002 full-eval reports (research R2 table: Gemma 4 E2B 10.8 t/s, 1514 ms; Qwen3.5 2B 12.4 t/s, 1081 ms; Qwen3.5 4B 6.0 t/s, 2783 ms; all from research R2's table), `speed.apple` estimated per research R4 with `apple_estimated: true`; validate against `specs/007-model-choices/contracts/models-catalog-v2.schema.json` (data-model.md §1 CatalogModel.kind, CatalogModel.prompt_format, CatalogModel.speed, CatalogModel.ttft_ms)
- [X] T002 [P] Add `ENV_DEBUG_TOTAL_MEM = "OFFLINEGLOSS_DEBUG_TOTAL_MEM"` (honoured only with feature `test-util`, like `OFFLINEGLOSS_DEBUG_AVAILABLE_MEM`) and `machine_class() -> MachineClass { Cpu, Apple }` (`apple` on macOS/aarch64) in `crates/core/src/sysmem.rs`; clear the variable in `crates/cli/tests/common/mod.rs` next to the available-memory one (research R3, R4)

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: format-2 catalog parsing and compatibility, model kind and prompt format, settings,
registry metadata, scripted engine — needed by every story

**⚠️ CRITICAL**: No user story work starts until this phase is complete

### Tests (write first)

- [X] T003 [P] Catalog format tests in `crates/core/tests/model_catalog.rs`: format 2 parses with every new field and with none (defaults `kind = general`, `prompt_format = chat`); `kind = translation` without `prompt_format = lang_tag` rejected; `default: true` on a translation model rejected; `speed` values ≤ 0 rejected; `note` longer than 160 chars rejected; format 1 files still parse; unknown format rejected (data-model.md §1 CatalogModel.kind, CatalogModel.prompt_format, CatalogModel.speed, CatalogModel.note)
- [X] T004 [P] Compatibility test in `crates/core/tests/model_catalog.rs`: `format1_from_v2(models-v2.json)` keeps only `kind = general` models, drops all format-2 fields, and equals the committed `crates/core/src/llm/models.json` byte-for-byte (pretty JSON + trailing newline); the result parses with a copy of 002's strict format-1 struct (`deny_unknown_fields`) (research R9)
- [X] T005 [P] Settings tests in `crates/core/src/settings.rs`: `translate.model` defaults to empty; `model.by_language` defaults to empty, accepts keys `zh`/`en`/`ru` only (other keys rejected with the key named), round trip keeps both (data-model.md §3 config translate.model, config model.by_language)
- [X] T006 [P] Scripted engine tests in `crates/core/src/test_util/llm.rs`: a `Seq2Seq` rule matches on the `<2xx>` tag and input text, streams tokens, honours cancellation; a `Chat` input never matches a `Seq2Seq` rule and vice versa (data-model.md §6 GenInput)

### Implementation

- [X] T007 Add `ModelKind { General, Translation }`, `PromptFormat { Chat, LangTag }`, `GenInput { Chat(Vec<ChatMessage>), Seq2Seq(String) }` in `crates/core/src/llm/mod.rs`; `GenRequest` carries `input: GenInput`; update existing chat call sites in `crates/core/src/llm/{translate,explain,service,eval}.rs` to `GenInput::Chat` with no behavior change (data-model.md §6)
- [X] T008 Catalog format 2 in `crates/core/src/llm/catalog.rs`: parse format 1 and 2 (format 2 fields `kind`, `prompt_format`, `speed {cpu, apple, apple_estimated}`, `ttft_ms {cpu}`, `note`) with the validation rules of data-model.md §1; built-in catalog switches to `models-v2.json`; default catalog URL becomes `…/models-latest/models-v2.json`; add `format1_from_v2()` (data-model.md §1 CatalogModel.kind, CatalogModel.prompt_format, CatalogModel.speed, CatalogModel.ttft_ms, CatalogModel.note; research R9)
- [X] T009 [P] Settings `translate.model` and `model.by_language` (map `Lang → model id`) in `crates/core/src/settings.rs`; `offlinegloss config get/set` handles both per contracts/cli.md `config` in `crates/cli/src/cmd/config.rs` (data-model.md §3 config translate.model, config model.by_language)
- [X] T010 [P] Registry stores `kind` and `prompt_format` in the `meta` JSON of `models` (from the catalog entry on install; default `general`/`chat` for rows written by 002) in `crates/core/src/llm/registry.rs` (data-model.md §4)
- [X] T011 [P] `ScriptedEngine` `Seq2Seq` rules in `crates/core/src/test_util/llm.rs` (data-model.md §6 GenInput)
- [X] T012 Verify `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo build -p offlinegloss-cli --no-default-features` pass; 002's CLI tests unchanged

**Checkpoint**: format 2 catalog loads; 002 behavior unchanged.

---

## Phase 3: User Story 1 — Better quality on a machine with more memory (Priority: P1) 🎯 MVP

**Goal**: the catalog shows tier, suitability and speed for this machine; Gemma 4 E4B is offered
for 16 GB machines; slow models warn before download; catalog notes are shown.

**Independent Test**: quickstart.md §2 — `model catalog` on the 16 GB laptop and at a simulated
8 GB; install and use Gemma 4 E4B.

### Tests (write first)

- [X] T013 [P] [US1] Tier/suitability/speed tests in `crates/core/tests/model_catalog.rs`: `fit_ram = mem_required/0.85 + 2.5 GiB`; tier boundaries 8 GiB and 16 GiB exactly and `Above16`; `suitable` needs device class and `fit_ram ≤ total`; at simulated 8, 16 and 32 GiB no suitable model would warn at load with an idle desktop (2.5 GiB used) (SC-001); `recommended` = suitable default, else the first suitable general model in catalog order, else none (data-model.md §2 recommended); speed class boundaries 4 and 8 t/s; words/s = 0.75 × tokens/s; Apple figure used on `MachineClass::Apple`, `estimated` flag carried, `None` without a figure (data-model.md §2, §6 SizeTier, SpeedClass, SpeedRef)
- [X] T014 [P] [US1] CLI tests in `crates/cli/tests/model.rs` (dev-fixtures, fixture catalog): `model catalog` columns `KIND TIER SPEED HERE`, marks `★`/`·`/blank, `(est.)` suffix, row order (general by tier, then translation); `--json` fields `kind`, `prompt_format`, `tier`, `suitable`, `speed`, `note`, and `recommended` unchanged in meaning; `OFFLINEGLOSS_DEBUG_TOTAL_MEM=8589934592` hides the 16 GB marks and moves ★ to `qwen3.5-2b-q4km`; the three 002 models keep `default`/`recommended` on a 16 GB machine (FR-005); every row shows license and attribution in `--json` (FR-007) (contracts/cli.md `model catalog`)
- [X] T015 [P] [US1] CLI tests in `crates/cli/tests/model.rs`: `model install` of a fixture model with `speed` class `slow` prints the slow-note on stderr before downloading; in scripts it proceeds, on a TTY `n` exits 130 with nothing downloaded, `--yes` skips the question; a model with a `note` prints `note: <note>` (contracts/cli.md `model install`; FR-006, FR-020)

### Implementation

- [X] T016 [P] [US1] CLI test in `crates/cli/tests/model.rs`: after a catalog refresh (fixture catalog served locally, as 002's tests do) that no longer lists an installed model, the model still translates (scripted engine) and `model catalog`/`model list` show it as `no longer offered` (spec edge case "catalog update removes a model")
- [X] T017 [US1] `SizeTier`, `SpeedClass`, `fit_ram`, `tier()`, `suitable()`, `speed_here()` in `crates/core/src/llm/catalog.rs`, using total memory from `crates/core/src/sysmem.rs` (with the debug hook); replace 002's `0.6 × total` rule for `recommended` with data-model §2's rule, including the no-fit note (data-model.md §2, §6 SizeTier, SpeedClass, SpeedRef)
- [X] T018 [US1] `model catalog` human table and JSON per contracts/cli.md `model catalog` in `crates/cli/src/cmd/model.rs` and `crates/cli/src/output.rs`, plus the `no longer offered` status for installed models missing from the catalog (keep 002's status if it already exists)
- [X] T019 [US1] `model install`: slow-note + `Continue? [y/N]` on a TTY, `--yes` flag, `note:` line for models with a note, in `crates/cli/src/cmd/model.rs` (contracts/cli.md `model install`)
- [X] T020 [US1] Add Gemma 4 E4B to `crates/core/src/llm/models-v2.json`: id `gemma-4-e4b-q4km`, `unsloth/gemma-4-E4B-it-GGUF` @ `bfc15c382204943c3a8fff0c750b94ae2364d7a3`, `gemma-4-E4B-it-Q4_K_M.gguf`, sha256 `85a896a047553e842f25297ee5b031d64ff30147d9c4af17b1e4b394cd1fab87`, size from the file, `mem_required` from `memory.rs` estimate checked against the measured 5.32 GiB peak, `recommended_for: ["desktop"]`, `default: false`, `speed.cpu` 6.15, `ttft_ms.cpu` 2788, license Apache-2.0 with attribution as the 002 Gemma entry; regenerate `models.json` (format 1) with `format1_from_v2` (research R2; data-model.md §1 CatalogModel.speed, CatalogModel.ttft_ms)
- [X] T021 [US1] Side-by-side review of Gemma 4 E4B against Gemma 4 E2B (SC-002): generate `target/llm-check/e4b-review.md` from the reports `20261210T110458Z-gemma-4-e4b-q4km` and `20261208T172838Z-gemma-4-e2b-q4km` in the same layout as `madlad-review.md`; the maintainer judges it; record the verdict in `specs/007-model-choices/research.md` R2; if E4B is not judged at least as good, remove T020's entry and regenerate `models.json`
- [X] T022 [US1] Add `note: "Strong for Chinese."` to `qwen3.5-4b-q4km` in `crates/core/src/llm/models-v2.json` (research R2; data-model.md §1 CatalogModel.note)
- [X] T023 [US1] Manual check on the 16 GB laptop (quickstart.md §2): catalog marks, install + use Gemma 4 E4B with a real download, translate and explain name the model; record the outcome in `specs/007-model-choices/quickstart.md` notes

**Checkpoint**: Story 1 works alone; defaults unchanged (FR-005).

---

## Phase 4: User Story 2 — Use a dedicated translation model (Priority: P2)

**Goal**: translation model separate from the general model; MADLAD-400 3B runs through the
encoder-decoder path; explain never uses a translation-only model.

**Independent Test**: quickstart.md §3.

### Tests (write first)

- [X] T024 [P] [US2] Prompt tests in `crates/core/src/llm/prompt.rs`: `lang_tag` prompt is exactly `<2{to}> {text}` for zh/en/ru; no system prompt, no chat template (research R1)
- [X] T025 [P] [US2] Sentence-splitting tests in `crates/core/tests/translate.rs`: split at `。！？.!?` keeping punctuation; pieces ≤ 200 tokens (token counter injected); never two paragraphs in one piece; paragraph breaks kept on rejoin; a single over-long sentence is split at the token limit (research R7)
- [X] T026 [P] [US2] Post-processing tests in `crates/core/tests/translate.rs`: leading whitespace trimmed; `&lt; &gt; &amp; &quot; &#39;` decoded; other text and punctuation unchanged (research R1 "Post-processing")
- [X] T027 [P] [US2] Role resolution tests in `crates/core/tests/model_registry.rs`: translate uses `--model` > `translate.model` > `model.active`; explain uses `--model` > `model.active` and rejects translation-only; missing/broken `translate.model` falls back with the note text; first installed translation model becomes `translate.model`, first general model `model.active`; `ModelChoice.reason` set (data-model.md §3 config translate.model, config model.active)
- [X] T028 [P] [US2] GGUF detection tests in `crates/core/tests/gguf.rs`: synthetic GGUF with architecture `t5` and `<2xx>` tokens → `translation`/`lang_tag`; `t5` without language tokens and no chat template → rejected as today; chat models unchanged (data-model.md §4)
- [X] T029 [P] [US2] Service tests in `crates/core/tests/translate.rs` with `ScriptedEngine`: a `lang_tag` model gets `GenInput::Seq2Seq` pieces in order, output streamed and joined with paragraph breaks, cancellation within one piece, history row names the model; a language not in the model's `langs` → general model with a note, or a usage error with explicit `--model` (FR-010, FR-012; contracts/cli.md `translate`)
- [X] T030 [P] [US2] CLI tests in `crates/cli/tests/model.rs`: `model use <general>` sets both roles and clears `translate.model`; `--for translate|explain`; translation-only with `--for explain|both` → exit 2 with the contract message; `model list` ROLE column and JSON `roles`; `model use` prints a model's `note` (contracts/cli.md `model use`, `model list`)
- [X] T031 [P] [US2] CLI tests in `crates/cli/tests/translate.rs` and `crates/cli/tests/explain.rs`: translation names the translation model, explanation the general model; only a translation model installed → translate works, explain prints dictionary entries + "needs a general language model", exit 6; removed translation model → note + general model (quickstart.md §3; SC-005)
- [X] T032 [P] [US2] CLI import test in `crates/cli/tests/import.rs`: a synthetic translation-only GGUF imports as `kind = translation` with `Imported <id> (translation-only, …)` (contracts/cli.md `model import`; FR-013)

### Implementation

- [X] T033 [P] [US2] Offline and idle-unload test in `crates/cli/tests/offline_llm.rs`: with a scripted translation-only model as the translation model, `translate` makes no network connection (as 002's offline test), and an interactive session unloads it after `model.idle_unload_secs` and reloads it on the next line (FR-012, SC-006)
- [X] T034 [US2] Encoder-decoder generate path in `crates/llama/src/engine.rs`: for `GenInput::Seq2Seq`, tokenize, `ctx.encode` with `n_ubatch` ≥ input tokens, decode from `model.decode_start_token()` greedily until end of generation, stream tokens, honour cancellation; context 1024 for `lang_tag` models (research R1)
- [X] T035 [P] [US2] `lang_tag` prompt builder in `crates/core/src/llm/prompt.rs` (research R1)
- [X] T036 [US2] Sentence splitting (one sentence per piece, revised in R7) for `lang_tag` models plus output post-processing in `crates/core/src/llm/translate.rs` (research R1, R7)
- [X] T037 [US2] `service::translate` builds `Seq2Seq` pieces for `lang_tag` models and checks `langs` in `crates/core/src/llm/service.rs` (contracts/cli.md `translate`)
- [X] T038 [P] [US2] Translation-only detection on import in `crates/core/src/llm/gguf.rs` and `crates/core/src/llm/install.rs`; memory estimate for `t5` in `crates/core/src/llm/memory.rs` checked against the spike's 3.26 GB peak (data-model.md §4; research R3)
- [X] T039 [US2] Role resolution (`ModelChoice { id, reason }`) and fallback notes in `crates/core/src/llm/registry.rs`; CLI engine selection uses it in `crates/cli/src/engine.rs` (data-model.md §3 config translate.model, config model.active)
- [X] T040 [US2] `model use --for`, `model list` ROLE/`roles`, `note:` on `model use` in `crates/cli/src/cmd/model.rs` (contracts/cli.md `model use`, `model list`)
- [X] T041 [US2] `translate` and `explain` commands use role resolution; explain's translation-only message and exit 6 in `crates/cli/src/cmd/translate.rs` and `crates/cli/src/cmd/explain.rs` (contracts/cli.md `translate`, `explain`)
- [X] T042 [US2] Add MADLAD-400 3B to `crates/core/src/llm/models-v2.json`: id `madlad400-3b-q4km`, `kind: translation`, `prompt_format: lang_tag`, `mtsdurica/madlad400-3b-mt-Q4_K_M-GGUF` @ `7f55e827c4c2fd1fdc52893879e18966d2867dba`, sha256 `fc56f16d215db71e856de3c3770974c867e3d95a782d415d4cfabc9fb470b8e4`, 1,858,124,864 bytes, `langs: ["zh","en","ru"]`, `recommended_for: ["desktop"]` (not on phones, research R6), `default: false`, `note: "Fast, but a bit weaker than the general models for Russian and Chinese; may drop details. Good as a backup."`, license Apache-2.0 + attribution (Google, MADLAD-400); format-1 `models.json` unchanged (translation models excluded) (research R1; data-model.md §1 CatalogModel.kind, CatalogModel.prompt_format, CatalogModel.note)
- [ ] T043 [US2] Full eval of MADLAD-400 3B with the CLI (not the spike) on the 16 GB laptop: ≥ 95 % in target language in every direction with sentence splitting, and median first-token time ≤ 2 s (SC-004; the reviewer verdict is already recorded in R1); set `speed.cpu` and `ttft_ms.cpu` in `crates/core/src/llm/models-v2.json` from its summary; record in `specs/007-model-choices/research.md` R1; drop T042's entry if SC-004 fails (FR-014)
- [X] T044 [US2] Manual check quickstart.md §3 including `unshare -rn` offline run (SC-006) and Ctrl-C in `translate -i`

**Checkpoint**: Stories 1 and 2 work independently.

---

## Phase 5: User Story 4 — Pick the model by language automatically (Priority: P2)

**Goal**: `model.by_language` rules route translations and explanations to a per-language model,
also inside an interactive session.

**Independent Test**: quickstart.md §3b.

### Tests (write first)

- [ ] T045 [P] [US4] Resolution tests in `crates/core/tests/model_registry.rs`: translate order `--model` > source-language rule > target-language rule > `translate.model` > `model.active` (zh→ru and ru→zh with one zh rule both pick it; two rules → source wins); explain uses the word-language rule only if it names a general model; a missing/broken rule model is skipped with `note: model for zh '<id>' is <status>; using '<next>'`; `reason` = `explicit` / `lang:zh` / `translate` / `active` (data-model.md §3 config model.by_language; FR-017, FR-018, FR-019)
- [ ] T046 [P] [US4] Registry test in `crates/core/tests/model_registry.rs`: removing a model removes the rules that name it and reports them (data-model.md §3 config model.by_language)
- [ ] T047 [P] [US4] CLI tests in `crates/cli/tests/model.rs`: `model use <id> --lang zh` → `Model for zh: …`; translation-only with `--lang` adds the explanations note; `--lang zh --clear`; `--lang` with `--for` → exit 2; `model list` ROLE shows `zh`, JSON `roles` has `lang:zh`; `model remove` says which rule went (contracts/cli.md `model use`, `model list`)
- [ ] T048 [P] [US4] CLI tests in `crates/cli/tests/translate.rs` and `crates/cli/tests/explain.rs` with two scripted general models and a zh rule: 10 mixed requests (zh→en, en→zh, ru→zh, ru→en, en→ru, explain 图书馆, explain книгами, …) each name the expected model in the header (`… · <id> (zh)`) and `--json` `model_reason` (SC-008)
- [ ] T049 [P] [US4] Interactive test in `crates/cli/tests/translate.rs`: `translate -i` with lines needing different models prints `loading <id> (<reason>)…` only on a change, holds one model at a time (scripted engine load/unload counter), and keeps `:to`/`:from`/`:unload` working (FR-019; contracts/cli.md `translate`)

### Implementation

- [ ] T050 [US4] Language-rule resolution and rule cleanup on remove in `crates/core/src/llm/registry.rs` (data-model.md §3 config model.by_language)
- [ ] T051 [US4] `model use --lang <lang> [--clear]`, ROLE/`roles` for rules, remove reporting in `crates/cli/src/cmd/model.rs` (contracts/cli.md `model use`, `model list`)
- [ ] T052 [US4] Per-request model resolution in `translate` (incl. interactive session switching: unload, then load, with the `loading` line) and `explain` in `crates/cli/src/cmd/translate.rs`, `crates/cli/src/cmd/explain.rs` and `crates/cli/src/engine.rs`; header shows the reason; `--json` gains `model_reason` (contracts/cli.md `translate`, `explain`)
- [ ] T053 [US4] Manual check quickstart.md §3b with Qwen3.5 4B for zh and Gemma 4 E2B active

**Checkpoint**: Stories 1, 2 and 4 work independently.

---

## Phase 6: User Story 3 — Compare models with the evaluation (Priority: P3)

**Goal**: eval runs translation-only models, writes a summary JSON per run, and `eval compare`
puts runs side by side.

**Independent Test**: quickstart.md §4.

### Tests (write first)

- [ ] T054 [P] [US3] Eval tests in `crates/core/tests/eval.rs` with `ScriptedEngine`: a translation-only model runs only the 180 translation items; report header `Kind | translation-only`; summary `words: []`, `explanations_supported: false`; general model summary has `directions` and `words` with medians matching the report (data-model.md §5 EvalSummary.header, EvalSummary.directions, EvalSummary.words, EvalSummary.explanations_supported; FR-015)
- [ ] T055 [P] [US3] Compare tests in `crates/core/tests/eval.rs`: 3 summaries → rows per direction and word language, `not supported` cells for translation-only; different `set_version` → error; snapshot of the Markdown table (data-model.md §5 EvalComparison)
- [ ] T056 [P] [US3] CLI tests in `crates/cli/tests/eval.rs`: `eval` writes `<stem>.summary.json`; `eval compare` accepts summary / stem / `.md` / `.jsonl` paths, needs ≥ 2, exit 2 for mixed set versions, exit 4 for a missing summary, writes `<out>/<timestamp>-compare.md`, `--json` shape (contracts/cli.md `eval`, `eval compare`)

### Implementation

- [ ] T057 [US3] Translation-only eval run and `<stem>.summary.json` writer in `crates/core/src/llm/eval.rs` (data-model.md §5 EvalSummary.header, EvalSummary.directions, EvalSummary.words, EvalSummary.explanations_supported)
- [ ] T058 [US3] `EvalComparison` builder and Markdown/JSON rendering in `crates/core/src/llm/eval.rs` (data-model.md §5 EvalComparison)
- [ ] T059 [US3] `eval compare <REPORT>... [--out]` and the translation-only summary line in `crates/cli/src/cmd/eval.rs` (contracts/cli.md `eval`, `eval compare`)
- [ ] T060 [US3] Manual check quickstart.md §4: compare Gemma 4 E2B, Gemma 4 E4B and MADLAD-400 3B reports (SC-007); check every catalog `speed.cpu` against its summary (within 2×, SC-003)

**Checkpoint**: all stories work independently.

---

## Phase 7: Polish & Cross-Cutting Concerns

- [ ] T061 [P] Update `docs/cli.md`: catalog columns, tiers, notes, `model use --for/--lang`, `model list` roles, translate/explain model choice and fallback, interactive switching, `eval compare`, `config` keys `translate.model` and `model.by_language`
- [ ] T062 [P] Update `README.md`: model choices (16 GB tier, translation model, per-language rules with the Chinese → Qwen example), MADLAD-400 attribution and license in the model licenses section
- [ ] T063 [P] Update `.github/workflows/llm-smoke.yml`: structure checks also for `<stem>.summary.json`; jq checks for the new `model catalog --json` fields
- [ ] T064 Run all of `specs/007-model-choices/quickstart.md` end to end on the 16 GB laptop and note results
- [ ] T065 Before release: publish `models-v2.json` and the regenerated `models.json` to the `models-latest` release (ask the maintainer first; outward-facing); check that a 002 binary's `model catalog --refresh` still works against the published `models.json` (research R9)
- [ ] T066 Mark 007 "Done" in `docs/roadmap.md`; note that Apple Silicon speed figures are estimates to be measured after the first release (research R4)

---

## Dependencies & Execution Order

- **Setup (Phase 1)** → **Foundational (Phase 2)** → user stories.
- **US1 (Phase 3)**: needs Phase 2 only. MVP.
- **US2 (Phase 4)**: needs Phase 2; independent of US1 except that both edit
  `crates/cli/src/cmd/model.rs` and `models-v2.json` (do them in sequence).
- **US4 (Phase 5)**: needs US2's role resolution (T039) and `model use` changes (T040).
- **US3 (Phase 6)**: needs Phase 2; the translation-only eval run (T057) needs US2's Seq2Seq
  path (T034–T037) for real runs, not for its scripted tests. T043 and T060 need T057–T059 if
  run through `eval`; T043 may run after Phase 6.
- **Polish (Phase 7)**: after the stories it documents; T065 last, after the maintainer agrees.

### Within each story

Tests first (must fail), then core, then CLI, then the manual check.

## Parallel Examples

```text
# Phase 2 tests together:
T003 model_catalog.rs (format)   T005 settings.rs   T006 test_util/llm.rs
# (T004 shares model_catalog.rs with T003: same author, one after the other)

# US2 tests together:
T024 prompt.rs   T025/T026 translate.rs   T027 model_registry.rs   T028 gguf.rs
T030 cli model.rs   T031 cli translate.rs/explain.rs   T032 cli import.rs   T033 cli offline_llm.rs

# US4 tests together:
T045/T046 model_registry.rs   T047 cli model.rs   T048/T049 cli translate.rs/explain.rs
```

## Implementation Strategy

1. **MVP**: Phases 1–3 (US1): format-2 catalog, tiers, Gemma 4 E4B, notes. Shippable alone
   once the catalog is published.
2. **US2**: translation model + MADLAD (after its CLI full eval, T043).
3. **US4**: per-language rules (Chinese → Qwen3.5 4B).
4. **US3**: eval comparison.
5. Polish, quickstart run, publish catalogs with the maintainer's agreement.
