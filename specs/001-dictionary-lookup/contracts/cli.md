# CLI Contract: `offlinegloss` (feature 001 commands)

Global options (all commands):

| Option | Meaning |
|---|---|
| `--data-dir <PATH>` | override data directory (also `OFFLINEGLOSS_DATA_DIR`) |
| `--json` | machine-readable output on stdout (one JSON document) |
| `--no-history` | do not record this invocation in history |
| `--color auto\|always\|never` | human output coloring (`NO_COLOR` respected) |

Environment: `OFFLINEGLOSS_DATA_DIR` (data directory), `OFFLINEGLOSS_CONFIG` (path of
`config.toml`, default: platform config dir), `NO_COLOR`.

Human output goes to stdout; diagnostics/progress go to stderr. With `--json`, errors are also
JSON on stdout: `{"error":{"code":"…","message":"…"}}`.

## Exit codes

| Code | Meaning | JSON `error.code` |
|---|---|---|
| 0 | success | — |
| 1 | lookup found nothing (suggestions may be printed) | `not_found` |
| 2 | usage error (bad args, empty query) | `usage` |
| 3 | network unavailable / download failed | `network` |
| 4 | data error (corrupt file, checksum mismatch, invalid StarDict, not writable) | `data`, `integrity` |
| 5 | refused (e.g. import id exists without `--replace` in non-interactive mode) | `conflict` |
| 130 | cancelled (Ctrl-C) | `cancelled` |

## Lookup

```
offlinegloss lookup <QUERY> [--lang zh|en|ru] [--limit <N>=20] [--dict <ID>]...
offlinegloss suggest <PREFIX> [--lang zh|en|ru] [--limit <N>=10]
```

Human output example:
```
книгами → книга  (instrumental plural)
── Russian–English (Wiktionary) ──────────────
книга  кни́га  noun
  1. book
     Я читаю книгу. — I am reading a book.
```

`lookup --json` (serialized `LookupResult`, see data-model §6):
```json
{
  "query": "книгами",
  "detected_lang": "ru",
  "hits": [
    {
      "dict_id": "wikt-en-ru",
      "dict_name": "Russian–English (Wiktionary)",
      "matched": { "kind": "form", "form": "книгами", "tags": "instrumental plural" },
      "entry": {
        "headword": "книга", "variants": [], "pron": "кни́га", "pos": "noun",
        "body": { "format": "structured",
                  "senses": [ { "gloss": "book", "tags": [],
                                "examples": [ { "text": "Я читаю книгу.", "translation": "I am reading a book." } ] } ],
                  "notes": null }
      }
    }
  ],
  "suggestions": []
}
```
`matched.kind` ∈ `exact | normalized | variant | form | pinyin | prefix`.
`body.format` ∈ `structured | html | text`; for `html`/`text` the field is `"content": "…"`.
Prefix hits (`matched.kind = "prefix"`) appear only when no higher-priority match exists.
Not found (no hits at any tier): exit 1, `hits: []`, and `suggestions` holds ≤ 10 headwords that
start with the longest leading part of the query having any match, e.g. `lookup библиотекарша` →
`"suggestions": ["библиотекарь"]`, `lookup книгв` → `"suggestions": ["книга"]`.

`suggest --json`: `{"prefix":"кни","suggestions":["книга","книжка","книжный"]}`.

## Dictionaries

```
offlinegloss dict catalog [--refresh]            # list catalog (cached when offline)
offlinegloss dict install <ID>...                # download + verify + activate (resumable)
offlinegloss dict update [<ID>...]               # update installed catalog dicts
offlinegloss dict list                           # installed, in order, with enabled flag
offlinegloss dict info <ID>                      # metadata incl. license & attribution
offlinegloss dict enable <ID> | disable <ID>
offlinegloss dict move <ID> --to <POSITION>
offlinegloss dict remove <ID> [--yes]
offlinegloss dict import <PATH.ifo> [--id <ID>] [--replace]
```

`dict catalog --json`:
```json
{ "offline": false, "fetched_at": "2026-12-06T12:00:00Z",
  "dictionaries": [ { "id": "cc-cedict", "name": "CC-CEDICT Chinese–English", "version": "2026.12.01",
      "source_langs": ["zh"], "target_langs": ["en"], "entries": 123000,
      "download_size": 9500000, "installed_size": 61000000, "license": "CC BY-SA 4.0",
      "status": "installed" } ] }
```
`status` ∈ `not_installed | partial | installed | update_available`.

`dict list --json`: `{"dictionaries":[{"id","name","version","origin","source_langs","target_langs","entries","enabled","position"}]}`.

`dict install` progress (stderr, human): `cc-cedict  [=====>    ] 4.1/9.5 MB  resumed`.
`--json` prints one result document at the end:
`{"installed":[{"id":"cc-cedict","version":"…"}],"up_to_date":[{"id":"…","version":"…"}],"failed":[{"id":"…","error":{"code":"integrity","message":"…"}}]}`
(exit 0 only if `failed` is empty; otherwise the exit code of the first failure). Ctrl-C keeps
the partial download (`.part`) and exits 130; running the same command again resumes it.
`dict update` without ids updates every installed catalog dictionary (`origin = catalog`).

`dict catalog` uses the cached catalog if it was fetched from the same `catalog_url` less than
24 h ago; `--refresh` always fetches. When the server is unreachable the cached catalog is
shown with `"offline": true` (human: a note on stderr); without a cache: exit 3.
`catalog_url` (config key, default: the `dicts-latest` GitHub release) must be `https://`;
plain `http://` is accepted only for `localhost`/`127.0.0.1`/`[::1]`.

`dict remove` without `--yes` asks on a TTY; otherwise it is refused with exit 2.
`dict enable|disable|move --json` print the dictionary's `dict list` item; `dict remove --json`
prints `{"removed":"<id>"}`; `dict info --json` prints the `dict list` item plus
`installed_at`, `license`, `attribution`, `source_url`, `built_at`.

`dict import` duplicate id: on a TTY asks `Replace existing dictionary 'x'? [y/N]`; otherwise
exit 5 unless `--replace`. The id defaults to an ASCII slug of the `.ifo` `bookname`
(`stardict-<8 hex>` for names without enough ASCII letters). Human output (stdout):
`Imported <name>: N entries (M skipped) as '<id>'.` — M counts articles with no supported field
type (research.md R5). `--json`: `{"id","name","entries","skipped","synonyms"}`. A missing or
corrupt file is exit 4 with the file named in the message; Ctrl-C exits 130 and leaves nothing
installed. Imported dictionaries have `source_langs`/`target_langs` = `["und"]`, so they are
used for every query language.

## History & favorites

```
offlinegloss history list [--search <TEXT>] [--limit <N>=50]
offlinegloss history delete <QUERY> [--lang <L>]
offlinegloss history clear [--yes]
offlinegloss fav add <QUERY> [--lang <L>] [--dict <ID> --headword <WORD>]
offlinegloss fav remove <QUERY> [--lang <L>] [--dict <ID> --headword <WORD>]
offlinegloss fav list
offlinegloss config get <KEY>
offlinegloss config set <KEY> <VALUE>          # e.g. history.enabled false
```

`history list --json`: `{"items":[{"query","lang","first_at","last_at","count"}]}`.
`fav list --json`: `{"items":[{"query","lang","dict_id","headword","added_at","dict_installed":true}]}`.

Only lookups with at least one hit are recorded, under the forced `--lang` or the detected
language (`und` if unknown); the same normalized query + language is one entry with a count.
History timestamps are RFC 3339 UTC with milliseconds. `history list` (human):
`LAST  LANG  COUNT  QUERY` table, newest first; `--search` matches a substring of the
normalized query. `history delete <QUERY>` without `--lang` deletes it in every language;
not in history → exit 1 (`not_found`); `--json`: `{"deleted":N}`. `history clear` asks on a
TTY, otherwise requires `--yes` (exit 2); `--json`: `{"cleared":N}`.

`fav add|remove` use `--lang` or the language detected from the word's script; `--dict` and
`--headword` must be given together. `fav add --json`: `{"added":true|false,"query","lang"}`
(`false` = already a favorite); `fav remove --json`: `{"removed":"<query>","lang"}`; removing
a non-favorite → exit 1.

`config get <KEY>` prints the effective value (default `catalog_url`, resolved `data_dir`);
`config set <KEY> ""` resets `catalog_url`/`data_dir`. Keys: `history.enabled` (true|false),
`catalog_url` (https://, or http:// for localhost), `output.color` (auto|always|never),
`data_dir` (absolute path). Unknown key or invalid value → exit 2. `--json`: `{"key","value"}`.

## Stability

The JSON shapes above are the stable contract for scripting; fields may be added, never
removed or renamed without a major version bump of the CLI.
