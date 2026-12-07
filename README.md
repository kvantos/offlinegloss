# OfflineGloss

Privacy-first offline dictionary and translator for **Chinese, English and Russian**.

- **Offline**: dictionaries are downloaded once and every lookup runs on your device. Nothing you
  look up is sent anywhere; the only network access is the dictionary catalog and downloads you
  start yourself.
- **Smart lookup**: inflected Russian forms (`книгами` → `книга`), stress marks and ё/е ignored,
  Chinese by simplified or traditional characters or by pinyin with or without tones
  (`tushuguan`, `tu2 shu1 guan3`), prefix suggestions when nothing matches.
- **Your own dictionaries**: import StarDict files (`.ifo` + `.idx` + `.dict`/`.dict.dz`).
- **History and favorites** stored locally; history can be turned off.

Status: feature 001 (dictionary lookup, command line) is implemented. Local AI translation,
a home server mode, the desktop GUI and the Android app follow — see
[docs/roadmap.md](docs/roadmap.md).

## Quick start

Requires [Rust](https://rustup.rs) 1.85 or newer (Linux or macOS). No system SQLite or OpenSSL.

```sh
cargo install --git https://github.com/kvantos/offlinegloss offlinegloss-cli
offlinegloss dict install cc-cedict
offlinegloss lookup 图书馆
```

```
── CC-CEDICT Chinese–English ─────────────────
图书馆 (圖書館)  tú shū guǎn
  1. library
```

More dictionaries: `offlinegloss dict catalog`, then `offlinegloss dict install wikt-en-ru`
(Russian→English with inflected forms), `wikt-en-zh`, `wikt-en-en`, … See the full
[command reference](docs/cli.md).

## Everyday use

```sh
offlinegloss lookup книгами            # → книга (instrumental plural)
offlinegloss lookup tushuguan          # pinyin without tones
offlinegloss suggest кни               # headwords starting with a prefix
offlinegloss dict import ~/dicts/My/My.ifo
offlinegloss history list
offlinegloss fav add книга
offlinegloss config set history.enabled false
```

Add `--json` to any command for scripting (stable output, see [docs/cli.md](docs/cli.md)).

## Building from source

```sh
git clone https://github.com/kvantos/offlinegloss && cd offlinegloss
cargo build --release            # binary: target/release/offlinegloss
cargo test --workspace           # no internet needed
```

Workspace: `crates/core` (dictionaries, lookup, user data — no network or UI code),
`crates/remote` (downloads), `crates/cli` (the `offlinegloss` command),
`tools/dictbuild` (builds the curated dictionary catalog; see its
[README](tools/dictbuild/README.md)). Design documents live in [specs/](specs/) and
[docs/architecture.md](docs/architecture.md).

## Data, privacy and storage

Everything is stored in one data directory (override with `--data-dir` or
`OFFLINEGLOSS_DATA_DIR`): the dictionaries, and `user.db` with your dictionary list, history
and favorites. Default location: `~/.local/share/offlinegloss` on Linux,
`~/Library/Application Support/offlinegloss` on macOS. Settings are in
`config.toml` in the platform config directory (`OFFLINEGLOSS_CONFIG` to override).
No telemetry; the download client sends no user or device information beyond a generic
`offlinegloss/<version>` user agent.

Installed size of the catalog dictionaries (December 2026 sources; download in brackets):
CC-CEDICT 37 MB (10 MB), `wikt-en-ru` 133 MB (21 MB), `wikt-en-zh` 73 MB (18 MB),
`wikt-en-en` 431 MB (104 MB), `wikt-ru-ru` 663 MB (89 MB), the other ru/zh-Wiktionary
directions 1–29 MB each.

## Dictionary data and licenses

The code is MIT-licensed ([LICENSE](LICENSE)). The curated dictionaries are separate works
under their own licenses, hosted as release assets and never bundled with the program:

| Dictionary | Source | License |
|---|---|---|
| `cc-cedict` | [CC-CEDICT](https://cc-cedict.org/wiki/), © MDBG and CC-CEDICT contributors | CC BY-SA 4.0 |
| `wikt-en-*`, `wikt-ru-*`, `wikt-zh-*` | [Wiktionary](https://www.wiktionary.org/) contributors, extracted with [wiktextract](https://github.com/tatuylonen/wiktextract) ([kaikki.org](https://kaikki.org)) | CC BY-SA 4.0 (and GFDL) |

`offlinegloss dict info <id>` shows the license, attribution and source of each installed
dictionary. Imported StarDict dictionaries keep whatever license they came with.

**Known gap**: direct Chinese↔Russian coverage is limited to what the Russian and Chinese
Wiktionaries contain, which is small. Large zh↔ru dictionaries (e.g. BKRS) have no clear
redistribution license, so they are not in the catalog; if you own a StarDict copy, import it.
