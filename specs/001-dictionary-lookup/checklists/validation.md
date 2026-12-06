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

Not built yet: `wikt-en-en` and the ru/zh-Wiktionary directions (≈1.1 GB more downloads);
they are part of T066.

## §2 First-time user path (SC-006)

- [x] `dict install cc-cedict` + `lookup 图书馆` → `图书馆 (圖書館) tú shū guǎn / library`, exit 0
      (against the local catalog). The README's 3-command path needs the published
      `dicts-latest` release — pending T066.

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
