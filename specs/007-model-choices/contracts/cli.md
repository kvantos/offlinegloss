# CLI Contract: `offlinegloss` (feature 007 changes)

Extends [002's CLI contract](../../002-local-llm/contracts/cli.md). Commands, options, exit
codes and JSON fields not mentioned here are unchanged; all changes are additive.

## `model catalog`

Human table gains `KIND`, `TIER` and `SPEED HERE`; 002's `LANGS` and `FOR` move to `--json`
only (the table must fit a terminal), the other 002 columns stay:

```
  ID                 NAME                    KIND       SIZE    MEMORY  TIER   SPEED HERE        LICENSE     STATUS
★ gemma-4-e2b-q4km   Gemma 4 E2B (4-bit)     general    3.1 GB  5.1 GB  16 GB  fast (~8 words/s)  Apache-2.0  installed
· gemma-4-e4b-q4km   Gemma 4 E4B (4-bit)     general    5.0 GB  5.6 GB  16 GB  usable (~4.6 words/s)  Apache-2.0  not_installed
  madlad400-3b-q4km  MADLAD-400 3B (4-bit)   translate  1.9 GB  3.5 GB  8 GB   fast (~6 words/s)  Apache-2.0  not_installed
```

- `★` = recommended for this machine: the device-class default if suitable, otherwise the
  first suitable general model (data-model §2);
  suitable but not default: `·`; not suitable: blank (data-model §2).
- `SPEED HERE` uses the reference figure for this machine class; `(est.)` is appended when the
  figure is an estimate; `–` when the catalog has none.
- Rows are ordered: general models by tier, then translation models.
- `--json`: each model gains `kind`, `prompt_format`, `tier` (`"8GB"`…), `suitable` (bool),
  `speed` (`{"class":"fast","tokens_per_s":9.5,"words_per_s":7.1,"estimated":false}` or `null`).
  `recommended` marks the ★ model (at most one); `default` is unchanged from 002.

## `model install`

Before downloading a model whose speed class here is `slow`, prints on stderr:
`note: <id> is slow on this machine (about <n> words per second; <size> download).`
On a TTY it asks `Continue? [y/N]` (exit 130 on no); in scripts it continues. `--yes` skips
the question. A model with a `note` (data-model §1) prints `note: <note>` on stderr before the
download. Everything else is 002 behavior.

## `model use`

```
offlinegloss model use <ID> [--for translate|explain|both]
```

- General model: default `both` → becomes `model.active` and clears `translate.model`;
  `--for translate` → only `translate.model`; `--for explain` → only `model.active`.
- Translation model: default and only allowed value `translate` → `translate.model`.
  `--for explain|both` → exit 2 `usage`: `madlad400-3b-q4km is a translation-only model; it
  cannot explain words`.
- Output: `Translation model: <id> (<name>).` and/or `Explanation model: <id> (<name>).`
  A model with a `note` also prints `note: <note>` on stderr.
- Language rules (FR-017): `model use <ID> --lang zh|en|ru` sets `model.by_language.<lang>`
  (any kind; output `Model for zh: <id> (<name>).`; for a translation-only model also
  `note: explanations of zh words keep using '<active>'`). `model use --lang <lang> --clear`
  removes the rule. `--lang` with `--for` → exit 2 `usage`.

## `model list`

Human table gains `KIND` and replaces `ACTIVE` with `ROLE` (`explain+translate`, `explain`,
`translate`, plus `zh`/`en`/`ru` for language rules, e.g. `explain+translate` or `zh`). JSON
entries gain `kind`, `prompt_format`, `roles` (array of `"explain"`, `"translate"`,
`"lang:zh"`…); `active` (002) stays = has role `explain`. `model remove` of a model named by a
rule also removes the rule and says so.

## `model import`

Also accepts a translation-only GGUF (encoder-decoder architecture with `<2xx>` language
tokens, research R1). It is registered with `kind = translation`; output says
`Imported <id> (translation-only, …)`. Other files still need a chat template (002).

## `translate`

- Model: `--model` > language rule (source, then target) > `translate.model` > `model.active`
  (data-model §3). `--model` may name a general or a translation model. The stderr header names
  the rule when one applied: `zh → en · qwen3.5-4b-q4km (zh)`; `--json` gains `model_reason`.
- Interactive mode: when the next request resolves to another model, stderr
  `loading <id> (<reason>)…`; the previous model is unloaded first.
- Missing/broken `translate.model`: stderr `note: translation model '<id>' is <status>; using
  '<active>'`, then 002 behavior with the general model.
- A translation model with a language it does not list in `langs`: exit 2 `usage` when the
  model was named with `--model`; otherwise the general model is used with a note.
- Header line, streaming, `--json` shape, Ctrl-C, interactive mode (`:to`, `:from`,
  `:unload`), idle unload, history: unchanged; `model` in JSON/history is the model actually used.

## `explain`

- Uses `--model`, else the rule for the word's language if it names a general model, else
  `model.active`. If that model is translation-only, or no general model is
  installed: dictionary entries are printed, then on stderr `AI explanation needs a general
  language model (translation-only models cannot explain words): run \`offlinegloss model
  catalog\`.`, exit 6 `model_needed`.

## `eval`

- With a translation-only model only translation items run; the summary prints
  `Words: not supported by this model (translation-only).` and the report header says
  `Kind | translation-only`. Not an error (exit 0).
- Each run also writes `<stem>.summary.json` (data-model §5).

## `eval compare` (new)

```
offlinegloss eval compare <REPORT>... [--out <DIR>]
```

- `REPORT` = a `.summary.json` file, or a report stem / `.md` / `.jsonl` path whose
  `.summary.json` sibling exists. At least 2.
- Different eval set versions: exit 2 `usage` (`reports use different eval sets: v1, v2`).
  Missing summary: exit 4 `data` (`<path>: no summary (re-run eval with this version)`).
- Writes `<out>/<timestamp>-compare.md` (default `<data>/eval/`) and prints the table to stdout:

```
| Direction | gemma-4-e2b-q4km | gemma-4-e4b-q4km | madlad400-3b-q4km |
|---|---|---|---|
| zh → en | 30/30 · 1.4 s · 11.1 t/s | 30/30 · 5.1 s · 4.3 t/s | 30/30 · 0.4 s · 8.2 t/s |
…
| Words zh | 10/10 structured | 10/10 structured | not supported |
```

- `--json`: `{ "set_version": 1, "models": [ {summary…} ], "rows": [ … ] }`.

## `config`

New keys (data-model §3), through 001/002's `config get|set` (an empty value clears a key):

- `translate.model` — `config set translate.model <id>`; empty = use `model.active`.
- `model.by_language.<lang>` — `<lang>` ∈ `zh`, `en`, `ru`; `config set model.by_language.zh
  <id>`; `config set model.by_language.zh ""` removes the rule. Another language key → exit 2 `usage` naming the
  key. The id is not checked against installed models at `set` time (a missing one triggers the
  fallback note at use); `model use --lang` is the checked way.

## Stability

Same rules as 002: JSON fields and exit codes are additive-only within 0.x.
