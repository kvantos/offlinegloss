# dictbuild

Builds the curated OfflineGloss dictionary catalog from openly licensed upstream data
(research.md R1, R7). Not shipped with the app. Run from the repository root.

| Catalog id | Source | Direction |
|---|---|---|
| `cc-cedict` | CC-CEDICT (MDBG) | zh→en |
| `wikt-en-ru`, `wikt-en-zh`, `wikt-en-en` | English Wiktionary (kaikki.org per-language extracts) | ru→en, zh→en, en→en |
| `wikt-ru-ru`, `wikt-ru-en`, `wikt-ru-zh` | Russian Wiktionary (kaikki.org `ru-extract`) | ru→ru, en→ru, zh→ru |
| `wikt-zh-zh`, `wikt-zh-en`, `wikt-zh-ru` | Chinese Wiktionary (kaikki.org `zh-extract`) | zh→zh, en→zh, ru→zh |
| `oewn-en` | Open English WordNet 2026 (WN-LMF XML from GitHub releases), with forms and register marks from the English Wiktionary extract | en thesaurus |

`oewn-en` has `kind = "thesaurus"`: one entry per word and word class with its synonyms by
sense, in WordNet's order, and the inflected forms of the English extract (`forms_source`) as
extra keys, so `issues` finds `issue`. Building it needs both cached sources (11 MB and 0.5 GB);
the result is 61 MB, 12 MB compressed.

Directions with fewer than `min_entries` (1,000) entries are built but not published.

## Commands

```sh
cargo run --release -p dictbuild -- pin [SOURCE...]        # record current upstream sha256 + date
cargo run --release -p dictbuild -- build [--only ID]... [--check-reproducible]
cargo run --release -p dictbuild -- publish --base-url URL  # → target/dictbuild/dist/
```

- Sources are cached in `target/dictbuild/cache/` (≈1.4 GB in total; the English extract alone
  is ≈0.5 GB compressed). `build` re-downloads a source only if the cached file does not match
  its pinned sha256, trying `url` first and then `mirror_url`.
- Built files go to `target/dictbuild/out/<id>.ogdict`; `publish` writes
  `<id>-<version>.ogdict.zst` (zstd level 19) and `catalog.json` to `target/dictbuild/dist/`.
  The generated catalog is validated with the same code the app uses.
- `version` and `built_at` come from the source's pinned `date`, and entries are inserted in
  source order, so the same pinned input always produces byte-identical `.ogdict` files
  (FR-017). `build --check-reproducible` builds every dictionary twice and compares sha256.

## Release procedure

1. `dictbuild pin` — upstream files are replaced in place (CC-CEDICT daily, kaikki.org on each
   re-extract), so pin right before building.
2. `dictbuild build --check-reproducible`, then spot-check: `dictbuild verify` and
   `dictbuild bench` (feature 001 Polish phase) and a few `offlinegloss lookup` calls after
   installing the files locally.
3. Create the release `dicts-YYYYMMDD` and publish with
   `--base-url https://github.com/kvantos/offlinegloss/releases/download/dicts-YYYYMMDD`.
   Upload everything in `target/dictbuild/dist/`, plus each cached source file from
   `target/dictbuild/cache/` as `src-<file name>` (the source mirror; assets must be ≤ 2 GiB).
4. Set `mirror_url` of each source in `sources.toml` to its `src-*` asset URL and commit
   `sources.toml` (tag message: the release name). Anyone can then rebuild that release.
5. Update the `dicts-latest` release: replace its `catalog.json` with this release's
   `catalog.json` (its URLs point to `dicts-YYYYMMDD`). The app's default `catalog_url` is
   `https://github.com/kvantos/offlinegloss/releases/download/dicts-latest/catalog.json`.

### Adding one dictionary to a release

A new catalog item (such as `oewn-en` in 009) can be released without rebuilding the others, so
their versions stay and users see no updates for them:

1. `dictbuild pin <source>` and `dictbuild build --only <id> --check-reproducible` for the new
   item only. Sources it shares with existing items (`forms_source`) keep their pins.
2. Put only the new `<id>.ogdict` in a folder and run `publish --out <folder> --dist <dir>`
   with the new release's `--base-url`. Its `catalog.json` has the one item.
3. Download the current `dicts-latest/catalog.json`, append that item to `dictionaries`, and set
   `generated_at` to the new one. The other items keep their URLs into their own releases.
   Before uploading, check the result with `catalog_url` pointing at a local copy:
   `dict catalog` and `dict install <id>`.
4. Create the release `dicts-YYYYMMDD` with the new `.ogdict.zst` and its source copy as
   `src-<file name>`, set that source's `mirror_url`, and commit `sources.toml`.
5. Replace `catalog.json` in `dicts-latest` only once the app that understands the item is on
   `main` (an older build ignores `kind` and would treat a thesaurus as a dictionary).

## Licenses

The code is MIT. The dictionaries are CC BY-SA 4.0 (Wiktionary content also GFDL; `oewn-en`
combines Open English WordNet, CC BY 4.0, and Princeton WordNet, WordNet License, with
Wiktionary data, so it is CC BY-SA 4.0 as a whole): built files
are derivative works, hosted as release assets separately from the code, and each carries
`license`, `attribution` and `source_url` metadata shown by `offlinegloss dict info <id>`.

## Testing a catalog locally

Serve `target/dictbuild/dist/` and point the app at it (plain http is allowed for localhost):

```sh
cargo run --release -p dictbuild -- publish --base-url http://127.0.0.1:8000
python3 -m http.server -d target/dictbuild/dist 8000 &
# in config.toml (see `offlinegloss` docs for its location):
#   catalog_url = "http://127.0.0.1:8000/catalog.json"
offlinegloss dict catalog && offlinegloss dict install cc-cedict
```
