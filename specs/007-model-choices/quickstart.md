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
| remove the translation model, `translate` | `note: translation model … is not installed; using …`, translation by the general model |
| `offlinegloss translate -i` with the translation model, two lines, Ctrl-C during output | streaming, `[cancelled]` within 1 s, exit 130 |
| `unshare -rn offlinegloss translate --to en "Я читаю книгу."` | works offline (SC-006) |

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

## 5. Compatibility

A 002 binary with `model.catalog_url` at the published `models.json` still runs
`model catalog --refresh` without errors after the 007 catalogs are published (research R9).
