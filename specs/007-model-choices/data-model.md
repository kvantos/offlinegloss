# Data Model: More Model Choices (007)

Extends [002's data model](../002-local-llm/data-model.md). Only changes are listed; everything
else (registry table, `ai_history`, memory estimate formula, state transitions) is unchanged.

## 1. Model catalog format 2 (`models-v2.json`): `CatalogModel` additions

002 binaries parse the catalog with unknown fields rejected and only accept `format: 1`
(research R9), so the new fields go into a **format 2** file published next to the old one:

- `models-latest/models.json` — format 1, unchanged schema, keeps serving 002 binaries. It may
  list the new *general* models (they need no new field), never translation-only models.
- `models-latest/models-v2.json` — format 2, the full catalog; the built-in copy of 007 binaries.

New fields (all optional in the schema, with defaults, so format 2 is a superset of format 1):

| field | example | rules |
|---|---|---|
| `kind` | `"general"` / `"translation"` | default `general`. `translation` = translation-only: never used for explanations (FR-002, FR-009) |
| `prompt_format` | `"chat"` / `"lang_tag"` | default `chat` (002 behavior: model's chat template). `lang_tag` = input is `<2xx> text`, run as encoder-decoder (R1). Required `lang_tag` when `kind = translation` |
| `speed` | `{"cpu": 9.5, "apple": 20.0, "apple_estimated": true}` | median generation tokens/s from the full eval on the reference machines (R4): `cpu` = 4-core laptop (CPU only), `apple` = Apple Silicon 16 GB. `apple_estimated` = derived, not measured. Optional; without it no speed is shown |
| `ttft_ms` | `{"cpu": 1400}` | median first-token time in the eval (cpu reference), optional |
| `note` | `"Fast, but a bit weaker … Good as a backup."` | optional, one sentence, ≤ 160 chars: a strength or known limit from the eval (FR-020; R1, R2). Shown by `model catalog --json`, `model install` and `model use` |

`langs` keeps its meaning (languages the model is recommended for); for a translation model it
lists the languages verified by the eval (`zh`, `en`, `ru`), not all 400+ the model knows.

Validation additions: `kind = translation` ⇒ `prompt_format = lang_tag`; `speed` values > 0;
`default: true` only on `kind = general` (defaults stay per device class, 002 rule).

## 2. Derived, not stored: size tier and suitability (FR-003, FR-004, R3)

`fit_ram = mem_required / 0.85 + 2.5 GiB` — the total memory a machine needs so that, with an
idle desktop using about 2.5 GiB, the load-time check (002: load when need ≤ 0.85 × available)
passes without a warning.

| tier shown | condition |
|---|---|
| `8 GB` | `fit_ram ≤ 8 GiB` |
| `16 GB` | `8 GiB < fit_ram ≤ 16 GiB` |
| `>16 GB` | above (imported models only; the catalog has no such entry, R2) |

`suitable` (this machine) = `device_class ∈ recommended_for` **and** `fit_ram ≤ total RAM`.

`recommended` (★, FR-003) = the `default: true` general model for this device class if it is
suitable; otherwise the first suitable `general` model for this device class in catalog order
(the catalog lists models in order of preference). With no suitable general model, nothing is
starred and `model catalog` prints `note: no catalog model fits this machine's memory well; the
smallest is <id>`. Example: on an 8 GB desktop Gemma 4 E2B (16 GB tier) is not suitable, so
Qwen3.5 2B (8 GB tier) gets the ★.
This replaces 002's `mem_required ≤ 0.6 × total` rule for the ★ mark (stricter on 8 GB,
looser above 16 GB; on 16 GB 002's three models keep their ★). `default` (recommended first
choice) is unchanged.

Speed class for this machine (`machine_class` = `apple` on macOS/aarch64, else `cpu`):

| class | tokens/s (reference figure for `machine_class`) |
|---|---|
| fast | ≥ 8 |
| usable | 4 – 8 |
| slow | < 4 |

Shown as words per second ≈ 0.75 × tokens/s (English output; research R4).

## 3. `config.toml` additions

```toml
[translate]
target = "en"        # 002
model = ""           # NEW: installed model id used for translations; "" = use model.active

[model.by_language]  # NEW (FR-017): language → installed model id; only listed languages
zh = "qwen3.5-4b-q4km"
```

Model roles (FR-008, FR-009, FR-017, FR-018): `model.active` = the **general model**
(explanations, and translations when `translate.model` is empty); `translate.model` = optional
**translation model** (any kind); `model.by_language` = optional **language rules** (keys `zh`,
`en`, `ru`; values installed model ids, any kind). Resolution:

- `translate`: `--model` > rule for the source language > rule for the target language >
  `translate.model` > `model.active`.
- `explain`: `--model` > rule for the word's language, if that model is `general` >
  `model.active`; the resolved model must be `general`.

`ModelChoice { id, reason }` carries why a model was chosen (`explicit`, `lang:zh`,
`translate`, `active`) for the stderr header and `--json`.
Fallback (edge case): if `translate.model` names a model that is missing or broken, translate
uses `model.active` and prints `note: translation model '<id>' is <status>; using '<active>'`.
A rule whose model is missing or broken is skipped the same way (`note: model for zh '<id>' is
<status>; using '<next>'`), and resolution continues with the next step. Removing a model
(`model remove`) also removes rules that name it.

`model use <ID> [--for translate|explain|both]` (contracts/cli.md): default `both` for a
general model (sets `model.active`, clears `translate.model`), `translate` for a translation
model (sets `translate.model`). First installed model: general → `model.active` (002);
translation → `translate.model`.

## 4. Registry (`models` table) — unchanged schema

`kind` and `prompt_format` of an installed model are taken from the catalog (catalog models) or
from the GGUF (imports): a GGUF whose architecture has an encoder (`t5`) and whose vocabulary
has `<2xx>` language tokens is `translation` / `lang_tag`; everything else must have a chat
template, as in 002. Stored in the existing `meta` JSON column (no migration).

## 5. Evaluation summary (`<stem>.summary.json`) and comparison

**`EvalSummary`** — the eval run (002) additionally writes it as `<stem>.summary.json`. Fields:
`format`, `header`, `complete`, `partial`, `directions`, `words`, `explanations_supported`:

```json
{ "format": 1, "header": { /* EvalHeader as in 002 report, + "kind": "general" */ },
  "complete": true, "partial": false,
  "directions": [ { "direction": "zh>en", "items": 30, "in_target": 30,
                    "median_ttft_ms": 1410, "median_tokens_per_s": 11.1 } ],
  "words": [ { "lang": "zh", "items": 10, "structured": 10, "matches": 10, "checked": 10,
               "median_total_ms": 25600 } ] }
```

For a translation-only model `words` is `[]` and `explanations_supported` is `false` (FR-015).

`EvalComparison` (built by `eval compare`, not stored except as output files): list of
summaries with the same `header.set_version`; rows per direction and per word language, one
column group per model. Different set versions → refused (exit 2).

## 6. Core domain types (sketch)

```rust
pub enum ModelKind { General, Translation }
pub enum PromptFormat { Chat, LangTag }           // LangTag: "<2{to}> {text}", encoder-decoder

pub struct GenRequest { /* 002 fields */ pub input: GenInput }
pub enum GenInput { Chat(Vec<ChatMessage>), Seq2Seq(String) }   // engine picks encode path

pub struct SpeedRef { pub cpu: Option<f32>, pub apple: Option<f32>, pub apple_estimated: bool }
pub enum SizeTier { Gb8, Gb16, Above16 }
pub enum SpeedClass { Fast, Usable, Slow }
```

`ScriptedEngine` gains a rule for `Seq2Seq` inputs so translation-only behavior is testable
without a model (constitution V).
