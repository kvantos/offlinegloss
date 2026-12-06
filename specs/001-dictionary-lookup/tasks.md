---

description: "Task list for feature 001 — Offline Dictionary Lookup (Core + CLI)"
---

# Tasks: Offline Dictionary Lookup (Core + CLI)

**Input**: Design documents from `specs/001-dictionary-lookup/`

**Prerequisites**: [plan.md](plan.md), [spec.md](spec.md), [research.md](research.md),
[data-model.md](data-model.md), [contracts/cli.md](contracts/cli.md),
[contracts/catalog.schema.json](contracts/catalog.schema.json), [quickstart.md](quickstart.md)

**Tests**: INCLUDED. Constitution principle V requires unit tests for core logic, and SC-004/SC-005
require automated offline/resume/integrity tests. Write each story's tests first and confirm
they fail before implementing.

**Organization**: Tasks are grouped by user story so each story can be implemented and verified
independently.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependency on incomplete tasks)
- **[Story]**: US1–US4 map to the user stories in spec.md
- Paths are relative to the repository root (Cargo workspace, see plan.md "Source Code")

---

## Phase 1: Setup (Shared Infrastructure)

**Purpose**: Workspace, crate skeletons and CI

- [X] T001 Create workspace `Cargo.toml` (members `crates/core`, `crates/remote`, `crates/cli`, `tools/dictbuild`; edition 2024; `rust-version = "1.85"`; `[workspace.dependencies]` for every crate listed in plan.md Technical Context; `[workspace.lints]` with `clippy::all = "warn"`, `unsafe_code = "forbid"`) and `rust-toolchain.toml` (`channel = "stable"`, components rustfmt, clippy)
- [X] T002 [P] Create `crates/core` skeleton (`Cargo.toml` named `offlinegloss-core` with feature `test-util`; `src/lib.rs` declaring modules from plan.md: error, lang, normalize, paths, settings, dict/{mod, ogdict, lookup, registry, install, catalog, stardict, render}, userdata/{db, history, favorites}, each an empty stub)
- [X] T003 [P] Create `crates/remote` skeleton (`offlinegloss-remote`; deps reqwest (feature `rustls` in 0.13) + `stream` and no default features, tokio, offlinegloss-core — added with their first use in T040/T041 to keep manifests warning-free; `src/lib.rs`, `src/download.rs`, `src/catalog_fetch.rs` stubs)
- [X] T004 [P] Create `crates/cli` skeleton: package `offlinegloss-cli`, `[[bin]] name = "offlinegloss"`; `src/main.rs` with clap derive global options `--data-dir`, `--json`, `--no-history`, `--color` and empty subcommands `lookup`, `suggest`, `dict`, `history`, `fav`, `config` per contracts/cli.md; `src/output.rs`, `src/cmd/{mod,lookup,dict,history,fav,config}.rs` stubs
- [X] T005 [P] Create `tools/dictbuild` skeleton (`publish = false`; clap subcommands `build`, `publish`, `verify`, `bench`; `src/{main,cedict,wiktextract,publish,verify,bench}.rs` stubs; empty `sources.toml`)
- [X] T006 [P] Add `.github/workflows/ci.yml`: jobs `fmt` (`cargo fmt --all --check`), `clippy` (`--workspace --all-targets -D warnings`), `test` on `ubuntu-latest` and `macos-14` (`cargo test --workspace`), `android-check` (`rustup target add aarch64-linux-android` + `cargo check -p offlinegloss-core --target aarch64-linux-android` with NDK clang from `android-actions/setup-android` / `nttld/setup-ndk`); use `Swatinem/rust-cache`
- [X] T007 Verify `cargo build --workspace` and `cargo clippy --workspace --all-targets -- -D warnings` pass on the skeleton

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: Domain types, normalization, `.ogdict` format, user database, CLI output plumbing — needed by every story

**⚠️ CRITICAL**: No user story work starts until this phase is complete

### Tests (write first)

- [X] T008 [P] Unit tests for language detection in `crates/core/src/lang.rs` (`#[cfg(test)]`): Han→zh, Cyrillic→ru, Latin→en-or-pinyin, mixed script, empty (research.md R4)
- [X] T009 [P] Unit tests for normalization in `crates/core/src/normalize.rs`: case, NFC vs NFD input, stress marks removed (`кни́га`→`книга`), `ё`→`е`, pinyin keys (`tú shū guǎn`, `tu2 shu1 guan3`, `TuShuGuan`, `lü4`/`lu:4`/`lv4` → `tushuguan`/`lv`) (research.md R3)
- [X] T010 [P] Round-trip tests for `.ogdict` in `crates/core/tests/ogdict.rs`: write a dictionary with structured/html/text bodies and all key kinds, reopen, read meta and entries; validation rejects unknown `format_version`, missing required meta, `entry_count` mismatch, bad `id` (data-model.md Meta.format_version, Meta.id, Meta.entry_count, Meta.license/attribution/source_url required for `origin = catalog`)
- [X] T011 [P] Tests for `user.db` open/migrate in `crates/core/tests/userdb.rs`: fresh DB gets `schema_version`, tables `dictionaries`, `history`, `favorites`; reopening is idempotent; two connections in parallel (WAL + busy timeout) both succeed
- [X] T012 [P] Activation tests in `crates/core/tests/activate.rs`: valid tmp file is renamed and registered; invalid file → tmp deleted, nothing registered; expected-id mismatch rejected; existing Dictionaries.id without replace → `Conflict`; replace keeps Dictionaries.enabled and Dictionaries.position; cancellation before rename leaves no tmp and no row (data-model.md §5)

### Implementation

- [X] T013 [P] Implement `CoreError` (thiserror; variants for Io, Sqlite, InvalidData{path, reason}, Integrity, NotFound, Conflict, NotWritable{path}) in `crates/core/src/error.rs`, with a `code()` returning the JSON error codes from contracts/cli.md (`data`, `integrity`, `conflict`, …)
- [X] T014 [P] Implement `Lang` (`Zh`, `En`, `Ru`, serde lowercase) and `detect_script()` in `crates/core/src/lang.rs`
- [X] T015 [P] Implement `normalize_key()` and `pinyin_key()` in `crates/core/src/normalize.rs` using `unicode-normalization` (research.md R3)
- [X] T016 [P] Implement data/config path resolution in `crates/core/src/paths.rs`: `--data-dir` > `OFFLINEGLOSS_DATA_DIR` > `config.toml data_dir` > `directories::ProjectDirs::from("", "", "offlinegloss")`; create dirs (`dictionaries/`, `dictionaries/.partial/`); delete stale `.partial/*.tmp` on open (keep resumable `*.part`); clear `NotWritable` error naming the path (research.md R8, spec edge case)
- [X] T017 [P] Implement `Settings` load/save for `config.toml` in `crates/core/src/settings.rs` (data-model.md §3: `data_dir`, `catalog_url`, `history.enabled` default true, `output.color` ∈ auto|always|never); missing file = defaults
- [X] T018 Implement domain types in `crates/core/src/dict/mod.rs`: `Entry`, `EntryBody` (serde-tagged `format`: `structured` with `senses`/`notes`, `html`/`text` with `content`), `Sense`, `Example`, `MatchKind` (tagged `kind`: exact|normalized|variant|form{form,tags}|pinyin|prefix), `EntryHit`, `LookupQuery`, `LookupResult` — JSON must match contracts/cli.md `lookup --json` exactly (data-model.md §6, Entries.body_format)
- [X] T019 Implement `.ogdict` writer and reader in `crates/core/src/dict/ogdict.rs`: schema from data-model.md §1 — meta keys Meta.format_version, Meta.id, Meta.name (non-empty), Meta.version, Meta.source_langs, Meta.target_langs, Meta.origin (`catalog`|`stardict`), Meta.license, Meta.attribution, Meta.source_url (all three required when Meta.origin = `catalog`), Meta.entry_count, Meta.built_at; columns Entries.id, Entries.headword (NOT NULL), Entries.variants (JSON array), Entries.pron, Entries.pos, Entries.body_format, Entries.body (NOT NULL); Keys.key, Keys.kind (values 0–3), Keys.entry_id (→ Entries.id), Keys.form, Keys.form_tags; bulk insert in one transaction, `CREATE INDEX keys_key ON keys(key, kind)` after insert, `VACUUM`; reader opens read-only; `validate()` per data-model.md §1 "Validation" (Meta.format_version known, required meta present incl. Meta.name non-empty and catalog license fields, Meta.id pattern `[a-z0-9-]{2,64}`, Meta.entry_count = `COUNT(*)`, `PRAGMA quick_check`)
- [X] T020 Implement `user.db` open + migrations in `crates/core/src/userdata/db.rs`: WAL, `busy_timeout` 5 s, `schema_version` table, migration 1 creates (data-model.md §2) `dictionaries` (Dictionaries.id PK, Dictionaries.file NOT NULL, Dictionaries.origin NOT NULL, Dictionaries.version NOT NULL, Dictionaries.enabled default 1, Dictionaries.position NOT NULL unique, Dictionaries.installed_at NOT NULL RFC 3339), `history` (History.query_key PK, History.query NOT NULL, History.lang NOT NULL, History.first_at/History.last_at NOT NULL, History.count NOT NULL CHECK ≥ 1), `favorites` (Favorites.id PK, Favorites.query NOT NULL, Favorites.lang NOT NULL, Favorites.dict_id NULL, Favorites.headword NULL, Favorites.added_at NOT NULL, UNIQUE(Favorites.query, Favorites.lang, Favorites.dict_id, Favorites.headword))
- [X] T021 Implement basic registry in `crates/core/src/dict/registry.rs`: `register(file)` (validates file, writes Dictionaries.file/Dictionaries.origin/Dictionaries.version from meta and Dictionaries.installed_at = now, appends at next Dictionaries.position), `list()` in position order with name/langs/license read from each file's meta, `open_enabled()`; prune rows whose file is missing and report them (data-model.md §2 Dictionaries)
- [X] T022 Implement shared activation in `crates/core/src/dict/activate.rs`: `activate(tmp_path, expected_id: Option<&str>, replace: bool, cancel)` → `ogdict::validate` → Meta.id equals expected id → conflict check on Dictionaries.id → atomic rename to `dictionaries/<id>.ogdict` → register or update the row preserving Dictionaries.enabled and Dictionaries.position; deletes the tmp file on every error or cancellation (data-model.md §5); used by install (US2) and StarDict import (US3)
- [X] T023 Add fixture builders behind feature `test-util` in `crates/core/src/test_util.rs`: `fixture_zh_en()` (图书馆/圖書館 with pinyin, 书, 图书), `fixture_ru_en()` (книга with forms книгами/книгу, ёлка, сталь and стать sharing form `стали`), `fixture_en()`; each writes an `.ogdict` into a temp data dir and registers it
- [X] T024 Implement CLI output plumbing in `crates/cli/src/output.rs`: human vs `--json` printing, color policy (`--color`, `NO_COLOR`, TTY detection), JSON error document `{"error":{"code","message"}}`, exit-code mapping 0/1/2/3/4/5 from contracts/cli.md; wire data dir + settings loading in `crates/cli/src/main.rs`

**Checkpoint**: `cargo test --workspace` green; fixtures can be created and registered

---

## Phase 3: User Story 1 — Look up a word offline (Priority: P1) 🎯 MVP

**Goal**: `offlinegloss lookup` / `suggest` return ranked entries from all enabled dictionaries, fully offline

**Independent Test**: In a temp data dir with fixture dictionaries and no network, `lookup 图书馆`, `книгами`, `tushuguan`, `圖書館`, `ЁЛКА`, `стали` give the expected hits; an unknown word exits 1 with suggestions (spec US1 scenarios 1–7)

### Tests for User Story 1 ⚠️

- [X] T025 [P] [US1] Lookup/ranking tests in `crates/core/tests/lookup.rs` using `test-util` fixtures: one test per acceptance scenario 1.1–1.6, plus `стали` → both lemmas, ranking order exact > normalized > variant > form > pinyin > prefix, prefix hits only when no higher tier matched, not-found suggestions via query shortening (`библиотекарша` → `библиотекарь`, `книгв` → `книга`), dictionary order respected, `--lang` override, limit (spec FR-002..FR-005)
- [X] T026 [P] [US1] Suggest tests in `crates/core/tests/lookup.rs`: prefix range query returns ≤ N headwords (kinds headword/variant/pinyin only), Cyrillic and Han prefixes, empty result
- [X] T027 [P] [US1] CLI tests in `crates/cli/tests/lookup.rs` (`assert_cmd` + `insta`): human and `--json` snapshots for `lookup книгами`, `lookup tushuguan`, `suggest кни`; not-found exits 1 with suggestions; empty query exits 2; `--json` matches contracts/cli.md shape

### Implementation for User Story 1

- [X] T028 [US1] Implement multi-dictionary lookup in `crates/core/src/dict/lookup.rs`: detect language (T014), compute normalized and pinyin keys, query `keys` per enabled dictionary (Keys.key/Keys.kind, data-model.md), map kinds to `MatchKind` (Keys.form/Keys.form_tags → `Form`), rank per research.md R3, dedupe same entry; prefix tier only when no higher tier matched; when nothing matched, fill `suggestions` (≤ 10) by shortening the query per research.md R3
- [X] T029 [US1] Implement `suggest()` in `crates/core/src/dict/lookup.rs` using the `key >= p AND key < p_next` range (research.md R3)
- [X] T030 [P] [US1] Implement terminal rendering for structured bodies in `crates/core/src/dict/render.rs`: headword, pron, pos, numbered senses, indented examples `text — translation`, notes
- [X] T031 [US1] Implement `lookup` and `suggest` commands in `crates/cli/src/cmd/lookup.rs`: options `--lang`, `--limit` (default 20 / 10), `--dict` filter; header line `книгами → книга (instrumental plural)` for form matches; groups per dictionary with `── <name> ──` rule; exit 1 on no hits (contracts/cli.md "Lookup")

**Checkpoint**: US1 complete — lookup works offline against fixture dictionaries (MVP)

---

## Phase 4: User Story 2 — Install dictionaries from the curated catalog (Priority: P1)

**Goal**: list catalog, install (resumable, verified), update, list/enable/disable/move/remove/info; plus the reproducible builder for real catalog data

**Independent Test**: Serve a fixture catalog + `.ogdict.zst` from a local HTTP server; install, interrupt and resume, tamper and reject, disable/enable and verify lookup changes; run catalog/list/lookup with networking disabled (spec US2 scenarios 1–5)

### Tests for User Story 2 ⚠️

- [X] T032 [P] [US2] Catalog tests in `crates/core/tests/catalog.rs`: parse valid catalog; reject items violating contracts/catalog.schema.json (CatalogItem.id pattern, CatalogItem.sha256 64 hex, CatalogItem.url must be `https://`, non-empty source/target langs); status computation `not_installed|partial|installed|update_available` against registry and `.partial/` (data-model.md §4)
- [X] T033 [P] [US2] Install pipeline tests (local files only) in `crates/core/tests/install.rs`: sha256 mismatch → `.part` deleted, `Integrity` error, nothing registered; corrupt zstd → temp deleted; Meta.id ≠ CatalogItem.id → rejected; update keeps Dictionaries.enabled and Dictionaries.position and swaps atomically; disk-full simulated via unwritable dir leaves no partial dictionary (data-model.md §5 "Catalog install / update")
- [X] T034 [P] [US2] Registry management tests in `crates/core/tests/registry.rs`: disable excludes from lookup; enable restores; move renumbers Dictionaries.position without gaps/duplicates; remove deletes file and row
- [X] T035 [P] [US2] Download tests in `crates/remote/tests/download.rs` with an in-process axum + `tower-http` `ServeDir` server: full download; resume from existing `.part` sends `Range` and appends (server 206); server ignoring Range (200) restarts cleanly; cancellation keeps `.part`; connection refused → network error; `install_rejects_checksum_mismatch` end-to-end
- [X] T036 [P] [US2] CLI tests in `crates/cli/tests/dict.rs`: `dict catalog` (live, then cached with `offline: true` when the server is down), `dict install` (progress on stderr, `--json` result doc, exit 3 offline, exit 4 integrity), `dict list|info|enable|disable|move|remove`, `dict update` — using the local server from T035 via `catalog_url` in config

### Implementation for User Story 2

- [X] T037 [P] [US2] Implement catalog model, validation, cache (`catalog.cache.json` with `fetched_at`) and status computation in `crates/core/src/dict/catalog.rs` (data-model.md §4; validate per contracts/catalog.schema.json: CatalogItem.id pattern, CatalogItem.name non-empty, CatalogItem.version, CatalogItem.source_langs/CatalogItem.target_langs non-empty ⊆ zh/en/ru, CatalogItem.entries ≥ 1, CatalogItem.download_size/CatalogItem.installed_size ≥ 1, CatalogItem.sha256 64 lowercase hex, CatalogItem.url `https://`, CatalogItem.license, CatalogItem.attribution, CatalogItem.source_url required)
- [X] T038 [US2] Implement install/update pipeline on local files in `crates/core/src/dict/install.rs`: verify sha256 of `.part` → decompress with `ruzstd` to `.partial/<id>.ogdict.tmp` → `activate(tmp, Some(CatalogItem.id), replace = true, cancel)` from `crates/core/src/dict/activate.rs`; decompression checks the cancel token between chunks; temp cleanup on every error/cancel path (data-model.md §5)
- [X] T039 [US2] Extend `crates/core/src/dict/registry.rs` with `set_enabled`, `move_to(position)`, `remove` (delete file + row), `info(id)` (meta incl. license, attribution, source_url — FR-012)
- [X] T040 [US2] Implement resumable download in `crates/remote/src/download.rs`: async `download(url, part_path, progress_cb, cancel)` with `Range: bytes=<len>-`, handles 206/200/416, streams to file with periodic flush, `CancellationToken` support, typed errors (Network, Http(status), Io)
- [X] T041 [US2] Implement `fetch_catalog(url)` in `crates/remote/src/catalog_fetch.rs`: GET with timeout, parse via core catalog, write cache; on network failure return cached catalog flagged `offline`
- [X] T042 [US2] Implement `dict catalog|install|update|list|info|enable|disable|move|remove` in `crates/cli/src/cmd/dict.rs`: tokio runtime, `indicatif` progress on stderr (show "resumed"), Ctrl-C → cancel token (keep `.part`), `--yes`/TTY confirmation for remove, JSON outputs per contracts/cli.md "Dictionaries"
- [X] T043 [P] [US2] Pin upstream sources in `tools/dictbuild/sources.toml`: CC-CEDICT release URL + sha256; wiktextract/kaikki JSONL snapshot URLs + sha256 for en/ru/zh Wiktionary extracts; per-output catalog id, name, langs, license, attribution, source_url (research.md R1, R7). *Done as: URLs and outputs committed; sha256/date are filled by the new `dictbuild pin` command right before a release (upstream files change in place), see tools/dictbuild/README.md*
- [X] T044 [P] [US2] Implement CC-CEDICT converter in `tools/dictbuild/src/cedict.rs`: parse `trad simp [pinyin] /gloss/…/`, Entries.headword = simplified form, Entries.variants = [traditional] when different, Entries.pron = diacritic pinyin, keys kind 0/1/3 (data-model.md Keys.kind), structured senses
- [X] T045 [US2] Implement wiktextract JSONL converter in `tools/dictbuild/src/wiktextract.rs`: stream line by line; per target catalog id filter by `lang_code`; map `word`, `pos` (normalized list, data-model.md Entries.pos), `senses[].glosses`/`examples`, `sounds` (IPA / pinyin / stressed form) → Entries.pron; `forms[]` → keys kind 2 with Keys.form and Keys.form_tags (skip table headers/romanizations); Chinese entries: trad/simp variants + pinyin keys; deterministic insertion order (sorted by headword, then source order). *Done as: source order of the sha256-pinned input (equally deterministic; avoids holding the 0.5 GB English extract in memory)*
- [X] T046 [US2] Implement `dictbuild build` and `publish` in `tools/dictbuild/src/{main,publish}.rs`: download pinned sources (verify sha256), build each `.ogdict` with Meta.origin = `catalog`, Meta.name, Meta.version = source date, Meta.source_langs/Meta.target_langs, Meta.license/Meta.attribution/Meta.source_url from `sources.toml`, Meta.built_at = source date; compress with `zstd` level 19, compute sha256/sizes, write `catalog.json` valid against contracts/catalog.schema.json; skip directions with < 1,000 entries (research.md R1); `build --check-reproducible` builds each dictionary twice into separate dirs and fails if the sha256 values differ (FR-017)
- [X] T047 [US2] Set the default `catalog_url` (GitHub release `dicts-latest/catalog.json`) in `crates/core/src/settings.rs` and document the release procedure in `tools/dictbuild/README.md`

**Checkpoint**: US1 + US2 work independently; real catalog can be built and published

---

## Phase 5: User Story 3 — Import my own StarDict dictionary (Priority: P2)

**Goal**: `dict import <path.ifo>` converts a StarDict dictionary into a registered `.ogdict`

**Independent Test**: Generate a StarDict fixture, import it, look up a headword, re-import to see the conflict behavior (spec US3 scenarios 1–4)

### Tests for User Story 3 ⚠️

- [X] T048 [P] [US3] StarDict fixture writer in `crates/core/src/test_util.rs` (`test-util`): writes `.ifo` (2.4.2 and 3.0.0 with `idxoffsetbits=64`), `.idx`, `.dict` or dictzip-compatible `.dict.dz`, optional `.syn`, with and without `sametypesequence`, HTML (`h`) and plain (`m`) articles
- [X] T049 [P] [US3] Parser/import tests in `crates/core/tests/stardict.rs`: all fixture variants import with correct word count and synonyms as keys (kind 1); unsupported types are skipped and counted; missing `.idx` / truncated `.dict` → error naming the file, nothing registered; unwritable data dir → error, no tmp left; id slug from `bookname`, `--id` override (data-model.md Meta.id pattern, Meta.origin = `stardict`, Entries.body_format html|text)
- [X] T050 [P] [US3] CLI tests in `crates/cli/tests/import.rs`: import then lookup shows HTML rendered as plain text; duplicate import without TTY exits 5; `--replace` replaces

### Implementation for User Story 3

- [X] T051 [US3] Implement StarDict parser in `crates/core/src/dict/stardict.rs`: `.ifo` key=value parsing (version, bookname, wordcount, synwordcount, idxfilesize, idxoffsetbits, sametypesequence), `.idx` records (NUL-terminated word + u32/u64 BE offset + u32 BE size), `.syn` (word + u32 index), `.dict.dz` via `flate2` full decompression, article type handling per research.md R5
- [X] T052 [US3] Implement import pipeline in `crates/core/src/dict/stardict.rs`: write `.partial/<id>.ogdict.tmp` (Meta.origin = `stardict`, Meta.name = `bookname`, Meta.version = `imported-<date>`, Meta.source_langs/Meta.target_langs = `und` unless given), checking the cancel token between articles, then `activate(tmp, None, replace, cancel)` from `crates/core/src/dict/activate.rs` (data-model.md §5 "StarDict import")
- [X] T053 [P] [US3] Extend `crates/core/src/dict/render.rs` with `html` → plain text via `html2text` (keep line breaks) and `text` passthrough
- [X] T054 [US3] Implement `dict import <PATH.ifo> [--id] [--replace]` in `crates/cli/src/cmd/dict.rs`: TTY confirmation prompt, exit 5 in non-interactive conflict, Ctrl-C → cancel token (tmp removed), summary `imported <name>: N entries (M skipped)`

**Checkpoint**: US1–US3 work independently

---

## Phase 6: User Story 4 — History and favorites (Priority: P3)

**Goal**: local lookup history with dedup/count, favorites that survive clearing, on/off setting

**Independent Test**: Three lookups → history list order/counts; star one; clear history; favorite remains; disable history → nothing recorded (spec US4 scenarios 1–4)

### Tests for User Story 4 ⚠️

- [X] T055 [P] [US4] History tests in `crates/core/tests/history.rs`: record dedups on History.query_key (normalized query + lang), increments History.count, updates History.last_at, keeps History.first_at; list newest first; search substring; delete one; clear all; two processes recording the same query concurrently end with History.count = 2 (data-model.md §2 History)
- [X] T056 [P] [US4] Favorites tests in `crates/core/tests/favorites.rs`: add/remove/list; uniqueness on (Favorites.query, Favorites.lang, Favorites.dict_id, Favorites.headword); survive history clear; `dict_installed = false` when the dictionary was removed (data-model.md §2 Favorites)
- [X] T057 [P] [US4] CLI tests in `crates/cli/tests/history.rs`: quickstart.md §6 sequence end-to-end; `--no-history` and `config set history.enabled false` record nothing; JSON shapes per contracts/cli.md

### Implementation for User Story 4

- [X] T058 [P] [US4] Implement history store in `crates/core/src/userdata/history.rs` (record, list(search, limit), delete(query, lang), clear): upsert on History.query_key, set History.query/History.lang, keep History.first_at, update History.last_at, increment History.count (data-model.md §2)
- [X] T059 [P] [US4] Implement favorites store in `crates/core/src/userdata/favorites.rs` (add, remove, list with `dict_installed` flag) storing Favorites.query, Favorites.lang, optional Favorites.dict_id + Favorites.headword, Favorites.added_at (data-model.md §2)
- [X] T060 [US4] Record successful lookups in `crates/cli/src/cmd/lookup.rs` unless `--no-history` or Settings `history.enabled = false` (only when ≥ 1 hit)
- [X] T061 [US4] Implement `history list|delete|clear` in `crates/cli/src/cmd/history.rs` and `fav add|remove|list` in `crates/cli/src/cmd/fav.rs` (contracts/cli.md "History & favorites"; `clear` asks unless `--yes`)
- [X] T062 [US4] Implement `config get|set` for known keys (`history.enabled`, `catalog_url`, `output.color`, `data_dir`) with validation in `crates/cli/src/cmd/config.rs`

**Checkpoint**: All four stories complete and independently testable

---

## Phase 7: Polish & Cross-Cutting Concerns

- [X] T063 [P] Add quality sets `tools/dictbuild/data/ru_forms_100.tsv` (form → expected lemma, common nouns/verbs/adjectives across cases/tenses) and `tools/dictbuild/data/zh_pinyin_100.tsv` (toneless pinyin → expected word)
- [X] T064 Implement `dictbuild verify` in `tools/dictbuild/src/verify.rs`: runs core lookup over installed real dictionaries; asserts SC-002 (≥ 95/100 correct lemma) and SC-003 (≥ 90/100 in top 5); prints failures
- [X] T065 Implement `dictbuild bench` in `tools/dictbuild/src/bench.rs`: cold first lookup and p95 over 1,000 mixed queries with all catalog dicts installed; checks SC-001 (< 1 s, < 100 ms)
- [ ] T066 Build and publish the first dictionary release: run `dictbuild pin` and `dictbuild build --check-reproducible` and `dictbuild verify`, upload assets + `catalog.json` to GitHub release `dicts-YYYYMMDD` and `dicts-latest`, then on a clean machine/data dir confirm `offlinegloss dict install cc-cedict && offlinegloss lookup 图书馆` (SC-006). *Partial: cc-cedict, wikt-en-ru, wikt-en-zh pinned, built reproducibly and verified locally (checklists/validation.md); remaining directions, GitHub upload and clean-machine check pending — needs the maintainer to create the releases*
- [X] T067 [P] Write `README.md`: what OfflineGloss is, privacy statement, install/build, 3-command quickstart (SC-006), data licenses and attribution, known zh↔ru coverage gap (research.md R1)
- [X] T068 [P] Add `docs/cli.md` user reference generated from/consistent with contracts/cli.md
- [X] T069 Offline verification test in `crates/cli/tests/offline.rs`: with `catalog_url` pointing at a closed port, all non-network commands succeed and network commands exit 3 (SC-004)
- [X] T070 Run full quickstart.md validation (§1–§6 locally; §7 with real data) and record results in `specs/001-dictionary-lookup/checklists/validation.md`
- [ ] T071 Update `docs/roadmap.md` status for 001 to "Done" after the PR is merged

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: none
- **Foundational (Phase 2)**: depends on Setup — blocks all stories
- **US1 (Phase 3)**: depends on Foundational only
- **US2 (Phase 4)**: depends on Foundational; uses US1 lookup only in its CLI tests (enable/disable effect)
- **US3 (Phase 5)**: depends on Foundational only (shared activation helper is in Phase 2)
- **US4 (Phase 6)**: depends on Foundational and the US1 `lookup` command (T031) for recording
- **Polish (Phase 7)**: verify/bench/publish need US1 + US2 (real data); docs after all stories

### Within Each Story

Tests first (must fail) → core logic → remote (US2) → CLI commands → checkpoint run.

### Parallel Opportunities

- Phase 1: T002–T006 in parallel after T001
- Phase 2: tests T008–T012 in parallel; T013–T017 in parallel; T018→T019→T021→T022/T023 sequential; T020 parallel with T018/T019
- US1: T025–T027 in parallel; T030 parallel with T028/T029
- US2: T032–T036 in parallel; T037, T043, T044 in parallel; dictbuild (T043–T046) parallel with T038–T042
- US3/US4: tests in parallel; T058/T059 in parallel
- After Phase 2, US1 and US2 core work can proceed in parallel (different files)

## Parallel Example: User Story 2

```bash
# Tests together:
Task: "Catalog tests in crates/core/tests/catalog.rs"
Task: "Install pipeline tests in crates/core/tests/install.rs"
Task: "Download tests in crates/remote/tests/download.rs"
# Independent implementation streams:
Task: "Catalog model in crates/core/src/dict/catalog.rs"
Task: "CC-CEDICT converter in tools/dictbuild/src/cedict.rs"
Task: "Pin upstream sources in tools/dictbuild/sources.toml"
```

## Implementation Strategy

### MVP First (User Story 1)

1. Phase 1 Setup → Phase 2 Foundational
2. Phase 3 US1 → **STOP and validate** with fixture dictionaries (quickstart.md §1, US1 rows of §3 via tests)
3. Commit / PR checkpoint

### Incremental Delivery

1. + US2 → real dictionaries installable (quickstart §2, §4) — first user-usable release
2. + US3 → StarDict users covered (§5)
3. + US4 → history/favorites (§6)
4. Polish → quality/perf verified on real data (§7), README

## Notes

- Commit after each task or logical group; one PR for the feature branch `001-dictionary-lookup`
- No test may use the internet (constitution V); real-data checks only in `dictbuild verify|bench`
- Keep `offlinegloss-core` free of HTTP/UI deps (constitution II) — enforce in review
