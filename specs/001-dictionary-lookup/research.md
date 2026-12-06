# Research: Offline Dictionary Lookup (001)

Each item: **Decision / Rationale / Alternatives considered**.

## R1. Curated dictionary sources and licenses

**Decision**: v1 catalog is built only from:

| Catalog id | Source | Direction(s) | License |
|---|---|---|---|
| `cc-cedict` | CC-CEDICT (MDBG) | zh→en (simplified + traditional + pinyin) | CC BY-SA 4.0 |
| `wikt-en-*` | English Wiktionary via wiktextract/kaikki.org: English, Russian, Chinese entries | en→en, ru→en (with inflected forms), zh→en (with pinyin) | CC BY-SA 4.0 (+GFDL), "Wiktionary contributors" |
| `wikt-ru-*` | Russian Wiktionary via wiktextract: Russian, English, Chinese entries | ru→ru (explanatory), en→ru, zh→ru | CC BY-SA 4.0 |
| `wikt-zh-*` | Chinese Wiktionary via wiktextract: Chinese, English, Russian entries | zh→zh, en→zh, ru→zh | CC BY-SA 4.0 |

Exact catalog ids are produced per extract and language (e.g. `wikt-en-ru` = Russian words
explained in English). Entry counts for the ru/zh-Wiktionary directions are measured during
the build; directions with fewer than ~1,000 useful entries are not published.

**Rationale**: all sources are openly licensed, regularly updated and machine-readable; the
English Wiktionary Russian extract contains full inflection tables, which satisfies FR-002/FR-004
("книгами → книга") without a morphology engine; Chinese entries carry pinyin and trad/simp forms.
Building every direction from one pipeline (wiktextract JSONL) keeps the build tool small.

**Alternatives considered**:
- *OpenRussian* (CC BY-SA, ru↔en with stress marks): useful, but its public dumps are partly
  outdated and its ru→en coverage overlaps Wiktionary. Deferred to backlog.
- *BKRS / БРуКС* (large zh↔ru): the best zh↔ru data, but no clear license text could be found
  on its site (only third-party claims of "free license"). **Not redistributed.** Users can
  import it themselves once DSL import exists (BKRS is distributed as DSL), or via StarDict
  conversions they already own.
- Rule-based Russian morphology (pymorphy-style OpenCorpora dictionaries): more coverage of
  rare forms, but a second large dataset and engine; Wiktionary forms are enough for SC-002.

**Known gap**: zh↔ru coverage in v1 is limited to what Russian/Chinese Wiktionary contain. The
LLM explanation (feature 002) and user-imported dictionaries cover the rest. Document in README.

**Attribution**: every `.ogdict` carries `license`, `attribution` and `source_url` metadata;
`dict info <id>` shows it (FR-012). Built files are CC BY-SA (share-alike) — hosted as release
assets separate from the MIT code.

## R2. Dictionary storage format

**Decision**: one SQLite file per dictionary (`<id>.ogdict`), read-only at runtime; schema in
[data-model.md](data-model.md). Distributed compressed as `<id>-<version>.ogdict.zst`.
User data (registry, history, favorites) in a separate `user.db` SQLite file (WAL mode).

**Rationale**: indexed exact/prefix lookups without custom file formats (constitution VI);
a single file per dictionary makes install/remove atomic (rename/delete); WAL + busy timeout
handle concurrent CLI processes (edge case "two lookups at once").

**Alternatives considered**: one big SQLite for all dictionaries (removing/updating one dict
becomes a slow delete; no atomic swap); FST-based index (`fst` crate) + blob file (faster and
smaller, but custom format and more code); FTS5 (full-text search not needed for headword
lookup).

## R3. Matching, normalization and ranking

**Decision**: every entry gets index keys of kinds `headword`, `variant` (traditional/simplified,
alternative spellings), `form` (inflected form → lemma) and `pinyin`. Keys are normalized:
NFC → lowercase → strip combining acute/grave (Russian stress) → ё→е. Pinyin keys: NFD,
strip tone diacritics and tone digits, remove spaces/apostrophes, `ü`/`u:`→`v`.
Query processing: normalize the query the same way; if it is Latin-script, also compute a
pinyin key. Ranking: exact headword (raw) > normalized headword > variant > form → lemma >
pinyin > prefix (prefix tier only when no higher tier matched); within a rank, dictionary order,
then shorter headword, then entry id. Not found: shorten the normalized query one character at a
time (minimum 1 Han character or 2 other characters) until a prefix query returns headwords;
return up to 10 of them as suggestions.
Prefix range query: `key >= p AND key < p_next` (p with last char incremented).

**Rationale**: covers FR-002/003 and acceptance scenarios 1.1–1.6 with plain index lookups.

**Alternatives**: ICU collation (heavy C dependency); fuzzy matching/edit distance (not
required by spec; can be added later behind the same API).

## R4. Language detection for queries

**Decision**: script heuristic: any Han char → zh; any Cyrillic → ru; Latin → "en or pinyin"
(search en dictionaries by key and zh dictionaries by pinyin key). `--lang` overrides.

**Alternatives**: `whatlang` (unreliable for single words; unnecessary for three languages).

## R5. StarDict import

**Decision**: parse `.ifo` (versions 2.4.2 and 3.0.0, `idxoffsetbits` 32/64,
`sametypesequence`), `.idx`, optional `.syn`; decompress `.dict.dz` fully with `flate2` (dictzip
is gzip-compatible) and copy each article into a new `.ogdict` (`body_format` = `html` for
types `h`/`g`/`x`, `text` for `m`/`t`/`y`; other types skipped with a count reported).
Markup is stored as-is and converted to text for terminal output with `html2text`.
Import id = slug of `bookname` (overridable with `--id`).

**Rationale**: converting once gives identical lookup behavior for imported and curated
dictionaries; keeping original markup lets the GUI (004) render richer formatting later.

**Alternatives**: reading StarDict files in place (two lookup code paths; dictzip random
access); existing `stardict` crates (small, unmaintained, incomplete type support — the format is
simple enough to own, ~300 lines).

## R6. Downloads (catalog + dictionaries)

**Decision**: HTTP code lives in the `offlinegloss-remote` crate (the crate for "anything that
talks to the network"; the server client joins it in feature 003). `reqwest` (rustls, streaming)
+ tokio. Resume with `Range: bytes=<n>-` when a `.part` file exists and the server answers 206;
otherwise restart. Integrity: sha256 of the compressed file must equal the catalog value, then
decompression (`ruzstd`, pure Rust) to a temp file, then core validates `meta` (format version,
id) and atomically renames into place, then registers it. Updates follow the same path and
replace the old file only after validation.
Catalog location: a `catalog.json` URL with a built-in default (project GitHub release
`dicts-latest`), overridable in config; the last fetched catalog is cached for offline listing.

**Rationale**: constitution II keeps HTTP out of core; core only gets local files, so all
install logic except the transfer is unit-testable without network (constitution V).

**Alternatives**: `ureq` blocking client (fine for CLI, but GUI/server will use tokio anyway);
downloading uncompressed files (3–5× larger); minisign signatures on the catalog (HTTPS +
checksums are sufficient for now; revisit if mirrors are added).

## R7. Hosting the curated dictionaries

**Decision**: GitHub Releases on the project repo, tag `dicts-YYYYMMDD`; assets ≤ 2 GiB each;
`catalog.json` uploaded with them and also as `dicts-latest`.
`tools/dictbuild` pins upstream snapshot URLs + sha256 in `tools/dictbuild/sources.toml`, and
writes deterministic output (inserts in the pinned source's order, fixed `built_at` = source date, `VACUUM`), so
anyone can rebuild and compare checksums (FR-017). `dictbuild pin` records the current upstream
sha256 and date; because upstream files are replaced in place, each release also uploads the
source files as `src-*` assets and `sources.toml` points `mirror_url` at them.

**Alternatives**: Hugging Face datasets (good bandwidth, extra account/tooling); own server
(maintenance).

## R8. Paths and configuration

**Decision**: `directories::ProjectDirs::from("", "", "offlinegloss")` → e.g.
`~/.local/share/offlinegloss` (data) and `~/.config/offlinegloss/config.toml` on Linux,
`~/Library/Application Support/offlinegloss` on macOS. Override order: `--data-dir` flag >
`OFFLINEGLOSS_DATA_DIR` env > config default. Config file is TOML and optional.

## R9. CLI stack

**Decision**: `clap` (derive) for commands; `--json` global flag emitting `serde_json`; human
output with plain text + optional color (`anstream`/`owo-colors`, disabled when not a TTY or
`NO_COLOR` is set); `indicatif` progress bars for downloads. Exit codes defined in
[contracts/cli.md](contracts/cli.md).

## R10. Testing approach

**Decision**:
- Unit tests in core: normalization, pinyin keys, ranking, `.ogdict` writer/reader round-trip,
  StarDict parser (fixtures generated by a test helper that writes `.ifo/.idx/.dict(.dz)/.syn`,
  so no third-party dictionary files are committed), install state machine with local files,
  history/favorites semantics.
- CLI integration tests with `assert_cmd` + `insta` snapshots for human and JSON output, against
  a tiny fixture dictionary in a temp data dir.
- Download tests against an in-process HTTP server (axum + `tower-http` `ServeDir`, which
  supports Range) — resume, checksum mismatch, offline (connection refused).
- SC-002/SC-003 quality sets (`tests/data/ru_forms_100.tsv`, `tests/data/zh_pinyin_100.tsv`)
  are checked by `dictbuild verify` against real built dictionaries — run before publishing a
  catalog, not in regular CI (data too large).
- SC-001 timing: `dictbuild bench` over the full catalog on the dev machine; result recorded
  in the release notes.

## R11. Toolchain

**Decision**: Rust stable, edition 2024, `rust-version = "1.85"` in the workspace,
`rust-toolchain.toml` with `channel = "stable"`, `rusqlite` with `bundled` feature (no system
SQLite needed on any platform, including Android later).
