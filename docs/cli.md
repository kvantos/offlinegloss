# `offlinegloss` command reference

User guide for the command-line tool. The authoritative contracts (exact JSON shapes and
stability rules) are [specs/001-dictionary-lookup/contracts/cli.md](../specs/001-dictionary-lookup/contracts/cli.md)
(dictionaries, history, settings) and
[specs/002-local-llm/contracts/cli.md](../specs/002-local-llm/contracts/cli.md) (models,
translation, explanations, evaluation); this page must stay consistent with them.

## Global options

| Option | Meaning |
|---|---|
| `--data-dir <PATH>` | data directory (also `OFFLINEGLOSS_DATA_DIR`) |
| `--json` | one JSON document on stdout, also for errors: `{"error":{"code","message"}}` |
| `--no-history` | do not record this lookup, translation or explanation in the history |
| `--color auto\|always\|never` | colors in human output (`NO_COLOR` is respected) |

`OFFLINEGLOSS_CONFIG` sets the path of `config.toml`. Results go to stdout; progress, hints
and errors to stderr.

## Exit codes

| Code | Meaning | JSON `error.code` |
|---|---|---|
| 0 | success | — |
| 1 | not found (lookup without hits, unknown id, word not in history/favorites) | `not_found` |
| 2 | usage error (bad arguments, empty query, unknown setting, missing `--yes` in a script) | `usage` |
| 3 | network unavailable or download failed | `network` |
| 4 | data error (corrupt or incomplete file, checksum mismatch, unsupported model file, directory not writable) | `data`, `integrity` |
| 5 | refused (dictionary or model id already exists, non-interactive) | `conflict` |
| 6 | no usable language model (none installed or active, or a build without local AI) | `model_needed` |
| 7 | not enough memory to load the model (override with `--force-load`) | `memory` |
| 130 | cancelled with Ctrl-C | `cancelled` |

## Looking up words

```sh
offlinegloss lookup <QUERY> [--lang zh|en|ru] [--limit 20] [--dict <ID>]...
offlinegloss suggest <PREFIX> [--lang zh|en|ru] [--limit 10]
```

The query language is detected from its script (Han → Chinese, Cyrillic → Russian, Latin →
English or pinyin); `--lang` restricts the search to dictionaries of that language, `--dict`
to specific dictionaries. Results are grouped by dictionary in your dictionary order. What
matches, best first:

1. the exact headword;
2. the headword ignoring case, stress marks, ё/е and extra spaces (`КНИ́ГА` → `книга`);
3. a variant spelling, e.g. traditional characters (`圖書館` → `图书馆`);
4. an inflected form (`книгами` → `книга`, shown as `книгами → книга  (instrumental plural)`);
5. pinyin with or without tones and spaces (`tushuguan`, `tu2 shu1 guan3`, `lv4`/`lu:4` for ǜ);
6. only if nothing above matched: headwords starting with the query.

If nothing matches at all, the exit code is 1 and up to 10 suggestions are shown, taken from
the longest beginning of the query that has matches (`библиотекарьь` → `библиотекарь`).

## Dictionaries

```sh
offlinegloss dict catalog [--refresh]       # downloadable dictionaries and their status
offlinegloss dict install <ID>...           # download, verify, install (resumes after interruption)
offlinegloss dict update [<ID>...]          # update installed catalog dictionaries (all by default)
offlinegloss dict list                      # installed, in lookup order
offlinegloss dict info <ID>                 # details incl. license, attribution, source
offlinegloss dict enable <ID> | disable <ID>
offlinegloss dict move <ID> --to <POSITION> # 0 = first
offlinegloss dict remove <ID> [--yes]
offlinegloss dict import <PATH.ifo> [--id <ID>] [--replace]
```

- **Catalog**: fetched from `catalog_url` (default: the project's `dicts-latest` GitHub release)
  and cached; a cache younger than 24 h is reused unless `--refresh`. Offline, the cached
  catalog is shown with a note (`"offline": true` in JSON).
- **Install / update**: every download is checked against the catalog's SHA-256 before it is
  installed; a corrupt download is deleted and nothing changes. Press Ctrl-C to stop — the
  partial download is kept and the same command resumes it. Updating keeps the dictionary's
  position and enabled state.
- **Import**: converts a StarDict dictionary (`.ifo`, `.idx` or `.idx.gz`, `.dict` or
  `.dict.dz`, optional `.syn` synonyms) into the same format as catalog dictionaries. HTML
  articles are shown as plain text. The id defaults to a slug of the dictionary's name. If the
  id exists, you are asked whether to replace it (in scripts: exit 5 unless `--replace`).
  Imported dictionaries are used for every query language.
- `dict remove` asks for confirmation; in scripts pass `--yes`.

## Local AI: translation and explanations

Translation and word explanations run a small language model on your computer. Nothing you
translate or explain leaves the device: these commands make no network connection at all.
They need a binary built with the `local` feature (the default) and an installed model.

### Models

```sh
offlinegloss model catalog [--refresh]      # models you can download; ★ = recommended here
offlinegloss model install <ID>...          # download, verify, install (resumes after Ctrl-C)
offlinegloss model list                     # installed models and their roles
offlinegloss model use <ID> [--for translate|explain|both]
offlinegloss model use <ID> --lang <zh|en|ru>   # use a model for one language
offlinegloss model use --lang <zh|en|ru> --clear
offlinegloss model info <ID>                # details, license, memory needed vs. available
offlinegloss model import <FILE.gguf> [--id <ID>] [--name <NAME>] [--replace]
offlinegloss model remove <ID> [--yes]
```

- **Catalog**: built into the program, replaced by the published `models-v2.json` (release
  `models-latest`) when that is newer. Only `--refresh` goes online; offline you get the
  cached or built-in list with a note. On a 16 GB laptop without a GPU:

  ```
    ID                 NAME                   KIND       SIZE    MEMORY  TIER   SPEED HERE             LICENSE     STATUS
  · qwen3.5-2b-q4km    Qwen3.5 2B (4-bit)     general    1.3 GB  2.4 GB  8 GB   fast (~9.3 words/s)    Apache-2.0  not installed
  ★ gemma-4-e2b-q4km   Gemma 4 E2B (4-bit)    general    3.1 GB  5.1 GB  16 GB  fast (~8.1 words/s)    Apache-2.0  not installed
  · gemma-4-e4b-q4km   Gemma 4 E4B (4-bit)    general    5.0 GB  6.3 GB  16 GB  usable (~4.6 words/s)  Apache-2.0  not installed
  · qwen3.5-4b-q4km    Qwen3.5 4B (4-bit)     general    2.7 GB  5.0 GB  16 GB  usable (~4.5 words/s)  Apache-2.0  not installed
  · madlad400-3b-q4km  MADLAD-400 3B (4-bit)  translate  1.9 GB  3.6 GB  8 GB   fast (~6.8 words/s)    Apache-2.0  not installed
  ```

  - **KIND**: `general` models translate and explain words; `translate` models (MADLAD-400)
    only translate.
  - **TIER**: the smallest machine the model is meant for: `8 GB`, `16 GB` or `>16 GB`
    of total memory, counting what a desktop session already uses.
  - **Marks**: ★ is the recommended model for this machine, · a model that fits it; a model
    without a mark needs more memory than this machine has.
  - **SPEED HERE**: measured on a 16 GB laptop CPU (`fast` ≥ 8 tokens/s, `usable` 4–8,
    `slow` below 4), in words per second. On Apple Silicon the figures are estimates, marked
    `(est.)`, until they are measured.
  - Some models carry a note, shown under the table, before a download and on `model use`
    (for example "Strong for Chinese." for Qwen3.5 4B). Installing a slow model asks first;
    `--yes` skips the question.
  - Installed models that the catalog no longer lists stay usable and are shown as
    `no longer offered`.

- **Install** works like `dict install`: SHA-256 check, `.part` file kept on Ctrl-C and
  resumed by the same command. The first general model becomes the active model; the first
  translation-only model becomes the translation model.
- **Roles**: the active model (`model.active`) explains words and translates. A translation
  model (`translate.model`) takes over translations. `model use <ID>` sets both roles for a
  general model and the translation role for a translation-only model; `--for` picks one.
  A translation-only model cannot explain words (`--for explain` exits 2).
- **Language rules** (`model.by_language`): `model use qwen3.5-4b-q4km --lang zh` sends
  translations from or into Chinese and explanations of Chinese words to that model.
  `model list` shows roles in the ROLE column (`explain`, `translate`, `zh`, …).
- **Import** registers your own GGUF file in place (it is never copied or deleted). The file
  must be complete and of a supported architecture. A chat model needs a chat template; a T5
  model with `<2xx>` language tokens (MADLAD-400) is imported as translation-only. Otherwise
  exit 4 with the reason. The id defaults to `file-<name>`.
- **Remove** deletes a downloaded model's file; an imported model is only unregistered.
  Roles and language rules that named the model are removed, and the command says so.
- **Memory**: before loading, the model's memory need is compared with the memory available
  now. Close to the limit you get a warning (a question on a terminal); above it, exit 7 with
  a hint to use a smaller model. `--force-load` loads anyway.

### Translate

```sh
offlinegloss translate "Я читаю книгу в библиотеке." --to zh
echo "图书馆在哪儿？" | offlinegloss translate --to ru
offlinegloss translate -i                   # interactive: one line = one request
```

- The source language is detected (`--from` to set it). The target is `--to`, else
  `translate.target`; if the text is already in that language, English is used (Russian
  when the default target is English). Text is limited to 10,000 characters.
- The translation is streamed as it is produced; stderr shows `ru → zh · <model>`, with the
  language of the rule when one chose the model (`ru → zh · qwen3.5-4b-q4km (zh)`).
- **Which model**: `--model`, else the rule for the source language, else the rule for the
  target language, else the translation model, else the active model. A model that is
  missing or broken, or a translation model that does not cover the language, is skipped
  with a note (`note: translation model 'madlad400-3b-q4km' is not installed; using
  'gemma-4-e2b-q4km'`). `--json` output names the model and the reason (`model_reason`:
  `explicit`, `lang:zh`, `translate` or `active`).
- A translation-only model translates one sentence at a time and keeps paragraph breaks.
- Interactive session commands: `:to <lang>`, `:from <lang>|auto`, `:unload`, `:quit`. The
  model stays loaded and is unloaded after `model.idle_unload_secs` without a request. When
  a line needs another model (a language rule), the session says `loading <id> (<reason>)…`
  and keeps one model loaded at a time.
- Ctrl-C stops the output (`[cancelled]`, exit 130); a cancelled translation is not saved.

### Explain a word

```sh
offlinegloss explain книгами --context "Он пришёл домой с книгами." [--lang en]
```

Shows the dictionary entries first, then `── AI explanation (<model>) ──` with base form,
part of speech, pronunciation, the meaning in your sentence (only with `--context`), up to 4
senses, up to 2 examples and a note. The installed dictionaries are given to the model as
reference, and the dictionary's headword wins over the model's. If the word is in no
installed dictionary, the explanation is marked `(not backed by a dictionary)`. If the model's
answer cannot be read as a structured explanation, its text is shown as
`(unstructured answer)`. Limits: word 100 characters, context 1,000. Without a model, the
dictionary entries are still printed and the command exits 6.

The model is `--model`, else the rule for the word's language if it names a general model,
else the active model. Translation-only models never explain words: with only such a model
installed, the dictionary entries are printed and the command exits 6.

### Evaluate a model

```sh
offlinegloss eval [--model <ID>] [--only translate|explain] [--limit N] [--out <DIR>]
offlinegloss eval compare <REPORT> <REPORT>... [--out <DIR>]
```

Runs the built-in evaluation set (v1: 90 sentences translated into both other languages,
30 per direction, and 30 words to explain) and writes a Markdown report, a JSONL file and a
summary (default `<data>/eval/<time>-<model>.md`, `.jsonl`, `.summary.json`). The summary shows, per direction, how often the
output was in the target language, time to first token and tokens per second, and per word
language how often the explanation was structured. The report has an empty `rating` column
for a bilingual reviewer. `--limit N` is a quick check with N items per direction. Ctrl-C
stops after the current item and writes a report marked incomplete (exit 130). A
translation-only model runs the translations only; its summary says words are not supported.

`eval compare` puts two or more runs side by side, one column per model, and writes
`<time>-compare.md`. A REPORT is a `.summary.json` file or a report (`.md`, `.jsonl` or the
name without extension) next to one. Runs of different eval set versions cannot be compared
(exit 2); a report without a summary (made by an older version) exits 4.

```
| Direction | madlad400-3b-q4km | gemma-4-e2b-q4km | gemma-4-e4b-q4km |
|---|---|---|---|
| zh → en | 30/30 · 0.4 s · 8.9 t/s | 30/30 · 1.4 s · 11.1 t/s | 30/30 · 2.7 s · 6.2 t/s |
| Words zh | not supported | 10/10 structured · 24.5 s | 10/10 structured · 43.7 s |
```

`translate`, `explain` and `eval` share `--model <ID>`, `--force-load` and `--threads <N>`.

## History and favorites

```sh
offlinegloss history list [--kind all|lookup|translate|explain] [--search <TEXT>] [--limit 50]
offlinegloss history show <ID>              # one translation or explanation in full
offlinegloss history delete <QUERY> [--lang <L>] | --id <ID>
offlinegloss history clear [--yes]
offlinegloss fav add <QUERY> [--lang <L>] [--dict <ID> --headword <WORD>] | --id <ID>
offlinegloss fav remove <QUERY> [--lang <L>] [--dict <ID> --headword <WORD>] | --id <ID>
offlinegloss fav list
```

Every lookup that finds something is recorded once per word and language, with a count and
the time of the last lookup; pinyin lookups are recorded as Chinese. Completed translations
and explanations are recorded too, each as its own item with a number (`translate #3`,
`explain #4`); `history list` merges both kinds by time. Clearing the history never removes
favorites, neither starred words nor starred translations and explanations. A favorite can
point to one dictionary entry (`--dict` + `--headword`); if that dictionary is removed, the
favorite stays and is marked "dictionary not installed".

## Settings

```sh
offlinegloss config get <KEY>
offlinegloss config set <KEY> <VALUE>      # empty value resets catalog_url / data_dir / model.*
```

| Key | Values | Default |
|---|---|---|
| `history.enabled` | `true` / `false` | `true` |
| `output.color` | `auto` / `always` / `never` | `auto` |
| `catalog_url` | `https://…` (plain `http://` only for localhost) | `dicts-latest` release |
| `data_dir` | absolute path | platform data directory |
| `model.active` | installed general model id (empty = none) | first installed general model |
| `translate.model` | model for translations (empty = the active model) | first installed translation-only model |
| `model.by_language.zh` (`.en`, `.ru`) | model for texts and words in that language (empty = no rule) | none |
| `model.catalog_url` | `https://…` (plain `http://` only for localhost) | `models-latest` release |
| `model.idle_unload_secs` | seconds without a request before the model is unloaded (0 = never) | `300` |
| `model.threads` | CPU threads, 0 = physical cores (at most 8) | `0` |
| `model.context` | context length in tokens, 0 = default for the device | `0` |
| `translate.target` | `zh` / `en` / `ru` | `en` |
| `explain.lang` | language of explanations: `zh` / `en` / `ru` | `en` |

## Scripting examples

```sh
offlinegloss --json lookup книгами | jq -r '.hits[0].entry.headword'      # книга
offlinegloss --json dict list | jq -r '.dictionaries[] | select(.enabled) | .id'
offlinegloss --json history list --limit 10 | jq -r '.items[].query'
offlinegloss --json translate "图书馆在哪儿？" --to en | jq -r .text
offlinegloss --json explain книгами | jq -r '.explanation.senses[]'
```
