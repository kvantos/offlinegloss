# Quickstart / Validation Guide: 001 Offline Dictionary Lookup

Proves the feature end-to-end. Commands and outputs follow [contracts/cli.md](contracts/cli.md);
storage follows [data-model.md](data-model.md).

## Prerequisites

- Rust stable (≥ 1.85), on Linux or macOS. No system SQLite or OpenSSL needed.
- A clean data directory: `export OFFLINEGLOSS_DATA_DIR=$(mktemp -d)`

## 1. Automated checks (CI gate)

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace            # unit + CLI integration + local-HTTP download tests; no internet
```
Expected: all green. Covers acceptance scenarios with fixture dictionaries (SC-004, SC-005).

## 2. First-time user path (SC-006: ≤ 3 commands)

```sh
cargo install --path crates/cli                 # or use target/release/offlinegloss
offlinegloss dict install cc-cedict
offlinegloss lookup 图书馆
```
Expected: entry `图书馆 tú shū guǎn` with sense "library"; exit 0.

## 3. Story 1 — lookup variants (after `dict install wikt-en-ru wikt-en-zh cc-cedict`)

| Command | Expected |
|---|---|
| `offlinegloss lookup книгами` | header `книгами → книга (instrumental plural)` |
| `offlinegloss lookup tushuguan` | `图书馆` among first 5 hits, `matched: pinyin` |
| `offlinegloss lookup "tu2 shu1 guan3"` | same as above |
| `offlinegloss lookup 圖書館` | same entry as `图书馆` (`matched: variant`) |
| `offlinegloss lookup ЁЛКА` / `елка` / `кни́га` | entries `ёлка` / `ёлка` / `книга` |
| `offlinegloss lookup стали` | both `стать` and `сталь` shown |
| `offlinegloss lookup zzzqqq; echo $?` | "not found" + suggestions; exit 1 |
| `offlinegloss --json lookup книга \| jq .hits[0].matched.kind` | `"exact"` |

## 4. Story 2 — catalog, resume, integrity, offline

```sh
offlinegloss dict catalog                      # ids, sizes, licenses, status
offlinegloss dict install wikt-en-en           # press Ctrl-C midway
offlinegloss dict install wikt-en-en           # prints "resumed", completes
offlinegloss dict disable cc-cedict && offlinegloss lookup 图书馆   # no cc-cedict hits
offlinegloss dict enable cc-cedict
offlinegloss dict info cc-cedict               # shows CC BY-SA 4.0 + attribution
```
Offline check: disconnect network (or `unshare -n` on Linux):
```sh
unshare -rn offlinegloss lookup книга          # works
unshare -rn offlinegloss dict catalog          # cached list, marked offline
unshare -rn offlinegloss dict install x; echo $?   # exit 3
```
Integrity is validated by the automated test that serves a tampered file (`cargo test -p
offlinegloss-remote install_rejects_checksum_mismatch`).

## 5. Story 3 — StarDict import

```sh
offlinegloss dict import ~/dicts/MyDict/MyDict.ifo
offlinegloss dict list                         # MyDict listed with word count
offlinegloss lookup <word from MyDict>         # HTML rendered as plain text
offlinegloss dict import ~/dicts/MyDict/MyDict.ifo </dev/null; echo $?   # exit 5 (exists)
```

## 6. Story 4 — history & favorites

```sh
offlinegloss lookup книга; offlinegloss lookup 图书馆; offlinegloss lookup книга
offlinegloss history list                      # книга first, count 2; 图书馆 count 1
offlinegloss fav add книга
offlinegloss history clear --yes && offlinegloss fav list   # книга still a favorite
offlinegloss config set history.enabled false && offlinegloss lookup дом && offlinegloss history list   # empty
```

## 7. Quality & performance (before publishing a catalog; not in CI)

```sh
cargo run --release -p dictbuild -- pin                            # record current upstream sha256
cargo run --release -p dictbuild -- build --check-reproducible     # all dictionaries, built twice
# install them (dict install from the release, or a local catalog — see tools/dictbuild/README.md)
cargo run --release -p dictbuild -- verify   # SC-002 ≥ 95/100 ru forms, SC-003 ≥ 90/100 pinyin top-5
cargo run --release -p dictbuild -- bench    # SC-001: p95 < 100 ms warm, first < 1 s
```
`verify`/`bench` use the app's data directory; pass `--data-dir` for another one. Results of the
last run: [checklists/validation.md](checklists/validation.md).
