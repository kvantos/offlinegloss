# CLI Contract: `offlinegloss` (feature 002 commands)

Extends [001's CLI contract](../../001-dictionary-lookup/contracts/cli.md): same global options
(`--data-dir`, `--json`, `--no-history`, `--color`), same split (results on stdout, progress and
diagnostics on stderr), same JSON error shape `{"error":{"code","message"}}`.

The commands below exist when the binary is built with the `local` feature (the default for
release builds). Without it, `translate`, `explain` and `eval` exit 6 with code `model_needed`
and a message saying this build has no local model support.

## Exit codes (additions)

| Code | Meaning | JSON `error.code` |
|---|---|---|
| 6 | no usable model (none installed, none active, or build without local support) | `model_needed` |
| 7 | not enough memory to load the model (override: `--force-load`) | `memory` |
| 4 | model file corrupt / unreadable / unsupported (also checksum mismatch, as in 001) | `data`, `integrity` |
| 130 | cancelled (Ctrl-C during download, load or generation) | `cancelled` |

Shared options of `translate`, `explain`, `eval`:

| Option | Meaning |
|---|---|
| `--model <ID>` | use this installed model instead of the active one |
| `--force-load` | load even if the memory check refuses (prints the estimate first) |
| `--threads <N>` | CPU threads (default: `model.threads` or physical cores) |

Testing hook (only in builds with the hidden `dev-fixtures` feature, as in 001):
`OFFLINEGLOSS_DEBUG_AVAILABLE_MEM=<bytes>` replaces the measured available memory, and
`OFFLINEGLOSS_TEST_ENGINE=<script.json>` replaces the model with the scripted engine
(research R13).

## `translate`

```
offlinegloss translate [TEXT] [--to zh|en|ru] [--from zh|en|ru] [-i|--interactive]
```

- TEXT, or standard input when TEXT is absent and stdin is not a TTY (the whole input is one
  request). With neither, or with `-i`, an interactive session starts: each line is one
  request; session commands are `:to <lang>`, `:from <lang>|auto`, `:unload` and `:quit`. The
  model stays loaded between requests and is unloaded after `model.idle_unload_secs` without a
  request (reloaded on the next one).
- Target: `--to`, else `translate.target`. When `--to` was omitted and the detected source
  equals the default target, the fallback target is `en` (or `ru` if the default target is
  `en`). When `--to` was given and equals the source: exit 2 `usage`, "source and target are
  both <lang>".
- Human output: the translation is streamed to stdout as produced, ending with a newline;
  stderr shows `ru → zh · gemma-4-e2b-q4km` before output, and load progress on first use.
- Ctrl-C: output stops, stderr prints `[cancelled]`, exit 130; nothing is saved to history.
- Empty/whitespace TEXT: exit 2. Text over 10,000 characters: exit 2 with the limit.
- `--json` (no streaming on stdout):

```json
{ "text": "我在图书馆读书。", "from": "ru", "to": "zh", "detected": true,
  "model": "gemma-4-e2b-q4km", "parts": 1, "ms": 1840 }
```

## `explain`

```
offlinegloss explain WORD [--context SENTENCE] [--lang zh|en|ru] [--from zh|en|ru]
```

- Prints the dictionary entries first (001 lookup format, top 3 hits), then a rule
  `── AI explanation (gemma-4-e2b-q4km) ──`, then the explanation as it completes:

```
книга  (noun)  [ˈknʲiɡə]
In this sentence: "with books" — instrumental plural of книга.
Senses:
  1. book
  2. register, ledger
Examples:
  Я читаю интересную книгу. — I am reading an interesting book.
Notes: книгами is the instrumental plural (with the preposition с, "with").
```

- `WORD` is at most 100 characters and `--context` at most 1000 (longer → exit 2, usage);
  a word whose language cannot be told from its script needs `--from` (exit 2 otherwise).
  Without `--context`, `meaning_in_context` is always omitted (null in JSON).
- While generating, stderr shows a spinner (the structured answer is printed when complete,
  research R8). Unstructured fallback prints `(unstructured answer)` then the raw text.
- No dictionary hit: prints `Not in installed dictionaries.` then the explanation with the note
  `(not backed by a dictionary)`.
- No model: dictionary entries are printed, then `AI explanation needs a language model: run
  \`offlinegloss model catalog\`.` on stderr, exit 6.
- `--json`:

```json
{ "word": "книгами", "context": "Он пришёл домой с книгами.", "lang": "en", "from": "ru",
  "model": "gemma-4-e2b-q4km", "dictionary": [ /* 001 LookupHit objects */ ],
  "backed_by_dictionary": true,
  "explanation": { "structured": true, "lemma": "книга", "pos": "noun",
                   "pronunciation": "ˈknʲiɡə", "meaning_in_context": "…",
                   "senses": ["book", "register, ledger"],
                   "examples": [{ "source": "…", "translation": "…" }], "notes": "…" } }
```

  Unstructured: `"explanation": { "structured": false, "text": "…" }`.

## `model`

```
offlinegloss model catalog [--refresh]
offlinegloss model install <ID>...
offlinegloss model list
offlinegloss model use <ID>
offlinegloss model import <FILE.gguf> [--id ID] [--name NAME]
offlinegloss model remove <ID> [--yes]
offlinegloss model info <ID>
```

- `catalog`: table `ID NAME SIZE MEMORY LANGS FOR LICENSE STATUS`, `FOR` = `desktop`/`phone`,
  `★` marks recommended for this device; STATUS as in 001 (`not_installed`, `partial`,
  `installed`, `update_available`). Uses the built-in catalog, or the cached/fetched published
  one when newer (`--refresh` fetches; offline → cached/built-in with a note, exit 0).
- `install`: same progress, resume (`.part`), sha256 check, Ctrl-C (exit 130, keep `.part`) and
  JSON shape as `dict install`. First installed model becomes active if none is.
- `list`: `ID NAME SIZE MEMORY ORIGIN STATUS ACTIVE`; JSON array of
  `{id,name,origin,path,file_size,mem_required,status,active}`.
- `use`: sets `model.active`; unknown id exit 1 `not_found`; broken model exit 4.
- `import` (desktop only; Android build: exit 2): checks the file is a readable GGUF of a
  supported architecture with a chat template, not truncated (tensor data fits the file), then
  registers it by absolute path. Invalid → exit 4 with the reason; existing id → exit 5 unless
  `--replace`.
- `remove`: deletes the catalog file (imported files are only unregistered, never deleted);
  clears `model.active` if it was active. Asks on a TTY, otherwise needs `--yes` (exit 2).
- `info`: all catalog/registry fields plus the memory estimate for this device and current
  available memory.

## `eval`

```
offlinegloss eval [--out DIR] [--only translate|explain] [--limit N]
```

- Runs the built-in evaluation set (`eval set v1`, research R9: 90 source sentences, each
  into both other languages = 180 translation items, 30 per direction; 30 words, 10 per
  language) on the active (or `--model`) model. `--limit N` runs only the first N items per
  direction and per word language (quick checks; the report is marked partial).
- Writes `<out>/<timestamp>-<model>.md` (report) and `.jsonl` (one line per item), default
  `<data>/eval/`. Prints progress to stderr and the summary table to stdout.
- Report header: model id/name/version/file sha256 (if known), eval set version, prompt
  version, threads, context, device class, date. Per item: input, output, ttft, total time,
  tokens/s, `in_target_lang` (script check), and for words `structured` and
  `matches_dictionary` (the dictionary's first gloss appears among the senses — informational),
  and an empty `rating` column for a bilingual reviewer (SC-004).
- Summary per direction: target-language rate, median ttft, median tokens/s; per language:
  structured rate.
- Ctrl-C: stops after the current item, writes the report for the items done (marked
  incomplete), exit 130.

## History & favorites (changes)

- `history list [--kind lookup|translate|explain|all]` (default `all`): rows merged by time;
  human columns stay those of 001 plus `KIND`: `LAST KIND LANG COUNT QUERY`, where AI rows
  show `translate #ID` / `explain #ID`, `ru→en` and `INPUT → RESULT` (truncated). JSON keeps
  the 001 fields (`query`, `lang`, `first_at`, `last_at`, `count`, also filled for AI rows)
  and adds `kind`, `id` (AI rows), `context`, `source_lang`, `target_lang`, `result` (an
  explanation as `lemma (pos): senses`), `model`, `favorite`.
- `history show <ID>`: full AI item (translation text, or the explanation with its
  dictionary entries); JSON has the full `explanation`.
- `history delete --id <ID>` deletes one AI item; `history clear` clears lookups and AI
  items, except AI items marked as favorites (as 001 keeps favorites).
- `fav add --id <ID>` / `fav remove --id <ID>` mark AI items; `fav list` shows both kinds.

## Stability

Same rules as 001: JSON field names and exit codes are stable within the 0.x series except for
additive fields; human output may change.
