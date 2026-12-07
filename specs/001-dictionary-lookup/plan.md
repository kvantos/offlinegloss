# Implementation Plan: Offline Dictionary Lookup (Core + CLI)

**Branch**: `001-dictionary-lookup` | **Date**: 2026-12-06 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/001-dictionary-lookup/spec.md`

## Summary

Create the Cargo workspace and the first vertical slice: an offline zh/en/ru dictionary usable
from the `offlinegloss` CLI. Dictionaries are per-dictionary SQLite files (`.ogdict`) with a
normalized key index (headword, trad/simp variant, inflected form → lemma, toneless pinyin),
installed from a curated catalog (CC-CEDICT + Wiktionary extracts, built reproducibly by
`tools/dictbuild`) or imported from StarDict. Downloads (resumable, sha256-verified) live in the
`remote` crate so core stays network-free. History and favorites are stored in `user.db`.
No LLM in this feature.

## Technical Context

**Language/Version**: Rust stable, edition 2024, MSRV 1.85

**Primary Dependencies**: core — `rusqlite` (bundled), `serde`/`serde_json`, `toml`,
`thiserror`, `unicode-normalization`, `flate2`, `ruzstd`, `sha2`, `html2text`, `directories`,
`time`; remote — `reqwest` (rustls, stream), `tokio`; cli — `clap`, `anyhow`, `indicatif`,
`anstream`/`owo-colors`; dictbuild — `zstd`, `serde_json` (streaming JSONL); tests — `assert_cmd`,
`insta`, `tempfile`, `axum` + `tower-http` (local Range-capable file server)

**Storage**: SQLite: one read-only `.ogdict` per dictionary + `user.db` (WAL); optional
`config.toml` ([data-model.md](data-model.md))

**Testing**: `cargo test` (unit, CLI integration via `assert_cmd`/`insta`, download tests against
an in-process HTTP server); `dictbuild verify|bench` for SC-001..003 on real data

**Target Platform**: Linux and macOS for this feature; core must also compile for
`aarch64-linux-android` (checked in CI with `cargo check`) so 005 is not blocked

**Project Type**: Rust workspace — library (core) + CLI; build tool

**Performance Goals**: p95 lookup < 100 ms warm, first lookup < 1 s, with all catalog dicts
installed (SC-001)

**Constraints**: fully offline except catalog/install; no telemetry; resumable, verified
downloads; no partially installed dictionaries; concurrent CLI processes safe

**Scale/Scope**: ~6–9 catalog dictionaries, largest ~0.5–1 M entries and several million form
keys (Russian/English Wiktionary); single local user

All unknowns resolved in [research.md](research.md) (R1–R11).

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-checked after Phase 1 design.*

| Principle | Check | Result |
|---|---|---|
| I. Privacy & Offline First | Only catalog fetch/install use network; queries/history never leave the device (FR-016); dictionaries downloaded, sha256-verified, never bundled | PASS |
| II. UI-Independent Core | `core` has no HTTP/UI/C++ deps (SQLite is bundled C but storage, not UI/HTTP/inference); HTTP isolated in `remote`; every capability exposed via CLI; domain types reusable as server wire types | PASS |
| III. Graceful Degradation | This feature *is* the degraded mode; works with no model/server; downloads cancellable (Ctrl-C keeps `.part` for resume) | PASS |
| IV. Server Contract | No server in this feature; JSON output shapes defined in [contracts/cli.md](contracts/cli.md) and designed for reuse in API v1 | N/A (prepared) |
| V. Deterministic Testing | All CI tests use fixtures and a local HTTP server; no internet; real-data quality checks run in `dictbuild verify`, outside CI | PASS |
| VI. Simplicity | SQLite instead of custom format; no morphology engine; no fuzzy search; OpenRussian/BKRS/DSL deferred. One extra workspace member (`tools/dictbuild`) — see Complexity Tracking | PASS (justified) |

**Post-design re-check (after Phase 1)**: unchanged — data model and contracts introduce no new
services, crates or protocols beyond those listed. PASS.

## Project Structure

### Documentation (this feature)

```text
specs/001-dictionary-lookup/
├── plan.md              # this file
├── research.md          # Phase 0
├── data-model.md        # Phase 1
├── quickstart.md        # Phase 1
├── contracts/
│   ├── cli.md           # command + JSON output contract
│   └── catalog.schema.json
└── tasks.md             # /speckit-tasks (not created here)
```

### Source Code (repository root)

```text
Cargo.toml                    # [workspace] members, shared deps, lints
rust-toolchain.toml
.github/workflows/ci.yml      # fmt, clippy, test (linux, macos), cargo check android target

crates/core/                  # offlinegloss-core
├── src/
│   ├── lib.rs
│   ├── error.rs              # CoreError (thiserror)
│   ├── cancel.rs             # CancelFlag (no async runtime in core)
│   ├── lang.rs               # Lang, script detection (R4)
│   ├── normalize.rs          # key + pinyin normalization (R3)
│   ├── paths.rs              # data/config dirs, overrides (R8)
│   ├── settings.rs           # config.toml
│   ├── dict/
│   │   ├── mod.rs            # Entry, EntryBody, Sense, MatchKind, LookupResult
│   │   ├── ogdict.rs         # .ogdict reader + writer + validation
│   │   ├── lookup.rs         # multi-dictionary query + ranking + suggest
│   │   ├── registry.rs       # installed dictionaries (enable/order/remove)
│   │   ├── activate.rs       # shared: validate tmp .ogdict → atomic rename → register (install + import)
│   │   ├── install.rs        # verify sha256 → decompress → activate (local files only)
│   │   ├── catalog.rs        # Catalog types, parse, cache, status computation
│   │   ├── stardict.rs       # StarDict parser → ogdict writer (R5)
│   │   └── render.rs         # html/text → terminal text
│   └── userdata/
│       ├── db.rs             # user.db open (WAL, busy_timeout), migrations
│       ├── history.rs
│       └── favorites.rs
│   └── test_util.rs          # feature `test-util`: fixture .ogdict/StarDict writers (no third-party data)
└── tests/                    # integration tests: ogdict, userdb, lookup, catalog, install, registry,
                              #   stardict, history, favorites

crates/remote/                # offlinegloss-remote (network only)
└── src/{lib.rs, download.rs, catalog_fetch.rs}   # Range resume, progress callback, cancel

crates/cli/                   # binary `offlinegloss`
├── src/{main.rs, output.rs, cmd/{lookup.rs, dict.rs, history.rs, fav.rs, config.rs}}
│                             # tests/: lookup, dict, import, history, offline
└── tests/                    # assert_cmd + insta snapshots; local HTTP server tests

docs/cli.md                   # user-facing CLI reference

tools/dictbuild/              # not shipped; builds catalog + verify + bench
├── sources.toml              # pinned upstream URLs + sha256
├── src/{main.rs, cedict.rs, wiktextract.rs, publish.rs, verify.rs, bench.rs}
└── data/{ru_forms_100.tsv, zh_pinyin_100.tsv}
```

**Structure Decision**: Cargo workspace per constitution; this feature creates `core`, `remote`,
`cli` and `tools/dictbuild`. `llama`, `server`, `gui` are added by features 002–004. The
`remote` crate is defined as "all network I/O" (downloads now, server client in 003).

## Implementation Notes (for /speckit-tasks)

- Order: workspace + CI → core normalize/lang → ogdict writer/reader → lookup/ranking (fixture
  dicts) → CLI lookup (Story 1 MVP) → catalog/install in core → remote download → CLI dict
  commands (Story 2) → dictbuild cedict + wiktextract → StarDict import (Story 3) → history /
  favorites (Story 4) → verify/bench + README.
- Story 1 is demonstrable with fixture dictionaries before any real data exists.
- `dictbuild` streams wiktextract JSONL (multi-GB) line by line; never loads it whole.
- Large inserts: one transaction, indexes created after bulk insert, then `VACUUM`.
- Cancellation: Ctrl-C during download flushes and keeps `.part`; during import/decompress
  deletes temp files.

## Complexity Tracking

| Violation | Why Needed | Simpler Alternative Rejected Because |
|-----------|------------|-------------------------------------|
| Extra workspace member `tools/dictbuild` (not in constitution's crate list) | FR-017 requires reproducible builds of curated dictionaries; needs heavy streaming/compression deps that must not enter shipped crates | Scripts in Python would add a second language/toolchain; putting the builder into `cli` would ship unneeded code and deps to users |
