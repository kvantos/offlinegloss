# Validation Record: 001 Offline Dictionary Lookup

Run of [quickstart.md](../quickstart.md) on 2026-12-06. Machine: Linux (Arch), 8 cores,
16 GB RAM, SSD; Rust 1.100, release build.

## §1 Automated checks

- [x] `cargo fmt --all --check` — clean
- [x] `cargo clippy --workspace --all-targets [--all-features] -- -D warnings` — clean
- [x] `cargo test --workspace --all-features` — 163 passed, 0 failed (includes the offline
      test `crates/cli/tests/offline.rs`, SC-004, and download/resume/integrity tests, SC-005)

## Real data used for §2–§7

Sources pinned with `dictbuild pin` on 2026-12-06 (sha256 in `tools/dictbuild/sources.toml`):
CC-CEDICT, kaikki.org English-Wiktionary Russian and Chinese extracts. Built with
`dictbuild build --only cc-cedict --only wikt-en-ru --only wikt-en-zh --check-reproducible`
(all three byte-identical on rebuild), published to a local directory and served from
`http://127.0.0.1` (`catalog_url` override), installed with `offlinegloss dict install`.

| id | entries | download | installed |
|---|---|---|---|
| cc-cedict | 125,552 | 9.7 MB | 36.7 MB |
| wikt-en-ru | 62,507 | 21.5 MB | 133.0 MB |
| wikt-en-zh | 195,019 | 18.2 MB | 73.3 MB |

The other seven catalog dictionaries were pinned on 2026-12-07 (kaikki.org English-Wiktionary
English extract, ru- and zh-Wiktionary extracts), built with `--check-reproducible` (all
byte-identical on rebuild), published and installed the same way:

| id | entries | download | installed |
|---|---|---|---|
| wikt-en-en | 961,140 | 103.9 MB | 431.3 MB |
| wikt-ru-ru | 459,990 | 88.8 MB | 663.2 MB |
| wikt-ru-en | 64,334 | 3.4 MB | 16.6 MB |
| wikt-ru-zh | 10,536 | 0.4 MB | 1.1 MB |
| wikt-zh-zh | 79,695 | 6.4 MB | 22.9 MB |
| wikt-zh-en | 78,255 | 4.5 MB | 18.3 MB |
| wikt-zh-ru | 98,811 | 6.2 MB | 28.6 MB |

Notes from building them:
- ru.wiktionary labels Mandarin entries `cmn`, not `zh`; `wikt-ru-zh` first built with 0
  entries and now uses `lang_code = "cmn"`. Its source has no pinyin field, so it is found
  by characters only.
- zh.wiktionary gives Russian nouns only the genitive and plural, so `wikt-zh-ru` does not
  resolve other inflected forms (`книгами` → not found; `wikt-en-ru` covers them).
- zh.wiktionary leaves some very common words without a gloss (`老師`, `天氣`: sense tagged
  `no-gloss`), and simplified spellings that are separate redirect pages (`鸡蛋`) have no
  entry; such words are missing from `wikt-zh-zh` or listed under the traditional form.
- About 2,300 `wikt-zh-zh` headwords (3%) are English technical terms with Chinese glosses
  that zh.wiktionary files under Chinese; harmless, kept.
- Spot checks in every direction gave the expected entries (`книгами` → книга in
  `wikt-ru-ru`, `library` in `wikt-ru-en`/`wikt-zh-en`, `老师` in `wikt-ru-zh`,
  `tushuguan` → 图书馆 in `wikt-zh-zh`, `went` → go in `wikt-en-en`).

## §2 First-time user path (SC-006)

- [x] `dict install cc-cedict` + `lookup 图书馆` → `图书馆 (圖書館) tú shū guǎn / library`, exit 0
      (against the local catalog).
- [x] Against the published release (2026-12-07), fresh data dir and config, default
      `catalog_url`: `dict catalog` lists all 10 dictionaries from `dicts-latest`,
      `dict install cc-cedict` downloads from `dicts-20261207`, `lookup 图书馆` → exit 0.
      Not tested on a separate machine; the fresh data dir and config stand in for one.

## §3 Story 1

- [x] `lookup книгами` → `кни́гами → книга  (instrumental plural; dated instrumental plural)`
- [x] `lookup tushuguan`, `lookup "tu2 shu1 guan3"` → `图书馆` first (pinyin)
- [x] `lookup 圖書館` → `图书馆` (variant)
- [x] `ЁЛКА` / `елка` → `ёлка` (plus Wiktionary's separate `елка` spelling entry); `кни́га` → `книга`
- [x] `lookup стали` → both `сталь` and `стать`
- [x] `lookup zzzqqq` → "Not found", exit 1 (no suggestions: no prefix of ≥ 2 letters matches)
- [x] `--json lookup книга` → `matched.kind = "exact"`
- [x] `lookup библиотекарьь` → "Did you mean: библиотекарь". Note: `библиотекарша` is *found*
      in real data (Wiktionary lists it as the feminine form of `библиотекарь`), so the spec
      example was changed to a typo.

## §4 Story 2

- [x] `dict catalog` lists ids, sizes, licenses, status; a leftover `.part` shows
      "partially downloaded"
- [~] Resume: Python's `http.server` used here ignores `Range`, so the client correctly
      restarted from 0 (200 response). Resuming with a Range-capable server is covered by
      automated tests (`resumes_with_range`, `interrupted_download_resumes`); re-check against
      GitHub release assets in T066.
- [x] `dict disable cc-cedict` → no CC-CEDICT hits; `enable` restores
- [x] `dict info cc-cedict` → CC BY-SA 4.0, attribution, source URL
- [x] `unshare -rn lookup книга` works; `unshare -rn dict catalog --refresh` shows the cached
      catalog marked offline; `unshare -rn dict install wikt-en-zh` → exit 3

## §5 Story 3

- [~] No real StarDict dictionary on this machine; verified with the generated fixtures
      (all format variants, HTML rendering, conflict exit 5, `--replace`) in
      `crates/core/tests/stardict.rs` and `crates/cli/tests/import.rs`. Re-check with a real
      dictionary before release.

## §6 Story 4

- [x] Lookups → `history list` newest first with counts; `fav add книга`;
      `history clear --yes` keeps the favorite; `config set history.enabled false` → nothing
      new recorded
- [x] Found and fixed: pinyin queries were recorded as `en`; now recorded as `zh`.
- [x] Found and fixed: `offlinegloss … | head` panicked with "Broken pipe"; stdout writes
      now exit quietly.

## §7 Quality & performance (3 dictionaries above)

- [x] `dictbuild verify` — SC-002: **98/100** (need 95). Misses: `идёт` (top hit is
      Wiktionary's separate `идет` spelling entry), `жила` (also a noun "vein").
- [x] `dictbuild verify` — SC-003: **94/100** in top 5 (need 90). Misses are frequent words
      outranked by rarer homophones: `yiyuan` 医院, `shijian` 时间, `yifu` 衣服,
      `xiangjiao` 香蕉, `renshi` 认识, `zhidao` 知道 — ranking has no word frequency yet
      (candidate improvement: order pinyin matches by a frequency list).
- [x] `dictbuild bench` — SC-001: first lookup (open + lookup, warm OS cache) **2.0 ms**
      (limit 1 s); 1,000 mixed lookups p50 0.13 ms, **p95 0.40 ms** (limit 100 ms),
      max 1.8 ms. Cold-disk timing not measured (needs root to drop the page cache); rerun
      with all catalog dictionaries in T066.
- [x] Wiktionary relation notes ("Holonym: …") were shown as examples; converter now keeps
      only typed examples/quotations, ≤ 3 per sense, quotations ≤ 300 characters.

### §7b The seven later dictionaries (installed alone)

- [x] `dictbuild bench` — first lookup **7.8 ms**; 1,000 lookups p50 0.42 ms, **p95 0.86 ms**,
      max 4.6 ms (with the 431 MB and 663 MB dictionaries enabled).
- [x] `dictbuild verify` — SC-003: **91/100** with `wikt-zh-zh` as the only Chinese source.
- [ ] `dictbuild verify` — SC-002: **91/100** with `wikt-ru-ru` as the only Russian source
      (the catalog meets SC-002 through `wikt-en-ru`, 98/100). The misses are separate
      ru.wiktionary entries for the same spelling that rank above the form match: surnames
      and place names that differ only in case (`Городов`, `Месяцев`, `Маленькая`), and
      words with their own page (`временем`, `братья`, `маленькая` "small bottle of vodka").
      Candidate improvement: rank a case-only match of a capitalized proper noun below a
      lowercase form match.

## Release `dicts-20261207` (T066)

- [x] GitHub release `dicts-20261207`: 10 `.ogdict.zst` files, `catalog.json` and the six
      pinned source files as `src-*` (sizes checked against the local files after upload).
      `dicts-latest` holds the same `catalog.json`.
- [x] Each source's `mirror_url` in `tools/dictbuild/sources.toml` points to its `src-*` copy;
      rebuilding `cc-cedict` from an empty cache with the upstream URL broken fetched the
      mirror and produced a byte-identical file.
- [x] Resume against GitHub: `wikt-en-en` interrupted at 19.5 MB, the rerun printed
      `resumed at 19.5 MB` and installed with the sha256 verified.
