# Quickstart / Validation Guide: 007 More Model Choices

Proves the feature end-to-end. Commands and output follow [contracts/cli.md](contracts/cli.md);
fields and rules follow [data-model.md](data-model.md); model choices and numbers come from
[research.md](research.md). Prerequisites as in
[002's quickstart](../002-local-llm/quickstart.md) (cmake, C++ compiler, a clean
`OFFLINEGLOSS_DATA_DIR`, dictionaries `cc-cedict wikt-en-ru wikt-en-en`).

## 1. Automated checks (CI gate)

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace          # ScriptedEngine incl. Seq2Seq rules; no model, no internet
```
Covers: catalog format 2 parsing and format 1 compatibility, tier/suitability/speed class at
simulated memory sizes (8/16 GB and above, SC-001), model roles and fallback, translation-only refusal
for explain, eval of a translation-only model, `eval compare`.

## 2. Story 1: larger models (16 GB machine)

| Command | Expected |
|---|---|
| `offlinegloss model catalog` | columns `KIND TIER SPEED HERE`; ★ on `gemma-4-e2b-q4km`; `gemma-4-e4b-q4km` marked suitable (`·`) with `usable` speed |
| `OFFLINEGLOSS_DEBUG_TOTAL_MEM=8589934592 offlinegloss model catalog` (dev-fixtures build) | nothing larger than the 8 GB tier marked suitable |
| `offlinegloss model install gemma-4-e4b-q4km` on a TTY | no slow-note (usable here); the slow-note and `Continue? [y/N]` are covered by `cargo test` with a fixture catalog entry whose speed is `slow` |
| `offlinegloss model use gemma-4-e4b-q4km && offlinegloss translate --to zh "Я читаю книгу."` and `offlinegloss explain книгами` | both work and name the model |

SC-001 load check: on the 16 GB reference laptop with an idle desktop, loading each model
marked suitable passes the memory check without a warning.

**Outcome (T023, 2026-12-14, 16 GB CPU laptop):**
- `model install gemma-4-e4b-q4km` printed the catalog note, downloaded 5.0 GB from the
  pinned URL, verified the checksum and activated the model.
- `model catalog` showed it as `·` (fits, not ★), 16 GB tier, `usable (~4.6 words/s)`.
- Loading was refused at first: with the usual desktop session open, 6.1 GB was available
  against the 6.3 GB figure. With `--force-load`, `translate` (ru→en, en→ru) and `explain`
  (`успеть`) worked and named `gemma-4-e4b-q4km`. The ru→en sentence took 11 s, including
  the load.
- On this laptop the desktop uses about 10 GB, not the 2.5 GiB idle figure in data-model §2.
  The `·` mark promises a fit only on a lightly loaded machine.

## 3. Story 2: dedicated translation model

```sh
offlinegloss model install madlad400-3b-q4km     # or the id chosen in research R1
offlinegloss model use madlad400-3b-q4km         # → "Translation model: …"
offlinegloss translate --to ru "我对这个问题有不同的看法。"
offlinegloss explain книгами
```
Expected: the translation header names the translation model; the explanation names the
general model (SC-005). Then:

| Step | Expected |
|---|---|
| `offlinegloss model use madlad400-3b-q4km --for explain; echo $?` | refusal message, exit 2 |
| fresh data dir with only the translation model installed: `translate` | works without `model use` |
| same, `explain книга; echo $?` | dictionary entries, "needs a general language model", exit 6 |
| remove the translation model, `translate` | translation by the general model, no note (`model remove` clears `translate.model`); the note appears when the configured model's file is missing or broken |
| `offlinegloss translate -i` with the translation model, two lines, Ctrl-C during output | streaming, `[cancelled]` within 1 s, exit 130 |
| `unshare -rn offlinegloss translate --to en "Я читаю книгу."` | works offline (SC-006) |

**Outcome (T044, 2026-12-14, 16 GB CPU laptop):**
- `model install madlad400-3b-q4km` printed the quality note, downloaded 1.9 GB from the
  pinned URL, verified it and made it the translation model, not `model.active`.
- With only MADLAD installed, `translate` worked: 我对这个问题有不同的看法。 → «У меня есть иное
  мнение по этому вопросу.» `explain` printed the dictionary part, then "AI explanation needs
  a general language model…", and exited 6.
- With Gemma 4 E2B imported, translations named `madlad400-3b-q4km` and explanations named
  `gemma-e2b`. `model use madlad400-3b-q4km --for explain` exited 2 with the refusal, and
  `model use madlad400-3b-q4km` printed the note.
- After `model remove madlad400-3b-q4km`, `translate` used the general model.
- `unshare -rn … translate --to en "Я читаю книгу."` gave "I'm reading a book." (no network).
- In `translate -i`, Ctrl-C during a long MADLAD translation printed `[cancelled]` within
  1 s; a second Ctrl-C while idle exited 130.
- Found during this check: packing several sentences into one piece made MADLAD drop a
  Chinese sentence, so R7 now sends one sentence per request. Output sentences are joined
  with the target language's spacing.

## 3b. Story 4: model by language

```sh
offlinegloss model install qwen3.5-4b-q4km        # prints the note "Strong for Chinese."
offlinegloss model use qwen3.5-4b-q4km --lang zh  # → "Model for zh: …"
offlinegloss translate --to zh "Я читаю книгу."   # header: ru → zh · qwen3.5-4b-q4km (zh)
offlinegloss translate --to en "Я читаю книгу."   # header names model.active
offlinegloss explain 图书馆                        # explained by qwen3.5-4b-q4km
offlinegloss explain книгами                      # explained by model.active
```

| Step | Expected |
|---|---|
| `offlinegloss translate -i`, lines `我每天早上七点起床。` then `:to zh` + `Я читаю книгу.` then `:to en` + `Я читаю книгу.` | `loading <id> (…)` only when the model changes; each header names the right model (SC-008) |
| `offlinegloss model list` | ROLE shows `zh` for Qwen |
| `offlinegloss model use madlad400-3b-q4km --lang ru`, then `explain книгами` | `note: explanations of ru words keep using …`; explanation by the general model |
| `offlinegloss model remove qwen3.5-4b-q4km` | says the zh rule was removed; zh requests use the usual model |
| `offlinegloss model use --lang zh --clear` | rule removed |

**Outcome (T053, 2026-12-14, 16 GB CPU laptop; Qwen3.5 4B and Gemma 4 E2B imported from
local files):**
- `model use qwen4b --lang zh` printed "Model for zh: qwen4b". `model list` showed ROLE `zh`
  for Qwen and `explain+translate` for Gemma.
- `translate --to zh "Я читаю книгу."` gave `ru → zh · qwen4b (zh)` and 我正在读书。.
  `--to en` gave `ru → en · gemma-e2b`. `explain 图书馆` used `qwen4b (zh)`;
  `explain книгами` used `gemma-e2b`.
- In `translate -i` with 我每天早上七点起床。, then `:to zh` and Я читаю книгу., then
  `:to en` and Я читаю книгу.: Qwen loaded once for the first two lines. Then
  `loading gemma-e2b (active)…` appeared once, and each header named the right model (SC-008).
- `model remove qwen4b` printed "Rule for zh removed.", and Chinese requests went to Gemma
  after that. The translation-only rule note (`--lang ru` with MADLAD) is covered by the CLI
  tests.

## 4. Story 3: evaluation and comparison

```sh
offlinegloss eval --model gemma-4-e2b-q4km
offlinegloss eval --model <16 GB model>
offlinegloss eval --model madlad400-3b-q4km     # translations only, "Words: not supported"
offlinegloss eval compare $OFFLINEGLOSS_DATA_DIR/eval/*.summary.json
```
Expected: one table, every direction for all three models, word rows "not supported" for the
translation model (SC-007). Comparing reports of different set versions: exit 2.

Quality gates (from the reports, research R2/R1): SC-002 for the 16 GB model, SC-004 for
MADLAD-400 3B (≥ 95 % target language per direction + reviewer ≥ 80 %), SC-003 speed figures
within 2× of the catalog.

**Outcome (T060, 2026-12-14, 16 GB CPU laptop):** full eval runs of MADLAD-400 3B
(7 min), Gemma 4 E2B (20 min) and Gemma 4 E4B (37 min). Each wrote a `.summary.json`.
MADLAD's summary printed "Words: not supported by this model (translation-only)."
`eval compare` printed one table with all six directions for all three models and
"not supported" in MADLAD's word rows (SC-007):

| Direction | madlad400-3b-q4km | gemma-4-e2b-q4km | gemma-4-e4b-q4km |
|---|---|---|---|
| zh → en | 30/30 · 0.4 s · 8.9 t/s | 30/30 · 1.4 s · 11.1 t/s | 30/30 · 2.7 s · 6.2 t/s |
| ru → en | 30/30 · 0.3 s · 9.0 t/s | 30/30 · 1.4 s · 11.8 t/s | 30/30 · 2.8 s · 5.9 t/s |
| Words ru | not supported | 10/10 structured · 25.6 s | 10/10 structured · 47.1 s |

SC-003: measured median tokens/s against the catalog `speed.cpu`: Gemma 4 E2B 11.5 vs 10.8,
Gemma 4 E4B 6.1 vs 6.15, Qwen3.5 4B 6.0 vs 6.0 and Qwen3.5 2B 12.4 vs 12.4 (the Qwen figures
come from their 002 reports); all within 1.1×. Mixed set versions and missing summaries are
covered by the CLI tests.

## 5. Compatibility

A 002 binary with `model.catalog_url` at the published `models.json` still runs
`model catalog --refresh` without errors after the 007 catalogs are published (research R9).

**Outcome (T064, 2026-12-14, before publishing):** a release build of `main` (002,
d96eb8b) with `model.catalog_url` at a local copy of the generated `models.json` ran
`model catalog --refresh` and exited 0. It listed the four general models and left out
MADLAD-400 (format 1 has general models only). The 007 binary read `models-v2.json` from the
same server.

**After publishing (T065, 2026-12-14):** `models-v2.json` and `models.json` on the
`models-latest` release are byte-identical to the files in the repository. Against the
published URLs, `model catalog --refresh` exited 0 with both binaries. The 002 build listed
the four general models, and the 007 build listed all five with tiers and speeds.

**End-to-end run (T064):** §1 passes (fmt, clippy, all tests, the build without local AI,
the Android check). §2–§4 were run on the 16 GB laptop on 2026-12-14 (outcomes above).
