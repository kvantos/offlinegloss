# `offlinegloss` command reference

User guide for the command-line tool. The authoritative contract (exact JSON shapes and
stability rules) is [specs/001-dictionary-lookup/contracts/cli.md](../specs/001-dictionary-lookup/contracts/cli.md);
this page must stay consistent with it.

## Global options

| Option | Meaning |
|---|---|
| `--data-dir <PATH>` | data directory (also `OFFLINEGLOSS_DATA_DIR`) |
| `--json` | one JSON document on stdout, also for errors: `{"error":{"code","message"}}` |
| `--no-history` | do not record this lookup in the history |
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
| 4 | data error (corrupt or incomplete file, checksum mismatch, directory not writable) | `data`, `integrity` |
| 5 | refused (dictionary id already exists, non-interactive) | `conflict` |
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

## History and favorites

```sh
offlinegloss history list [--search <TEXT>] [--limit 50]
offlinegloss history delete <QUERY> [--lang <L>]
offlinegloss history clear [--yes]
offlinegloss fav add <QUERY> [--lang <L>] [--dict <ID> --headword <WORD>]
offlinegloss fav remove <QUERY> [--lang <L>] [--dict <ID> --headword <WORD>]
offlinegloss fav list
```

Every lookup that finds something is recorded once per word and language, with a count and
the time of the last lookup; pinyin lookups are recorded as Chinese. Clearing the history
never removes favorites. A favorite can point to one dictionary entry (`--dict` +
`--headword`); if that dictionary is removed, the favorite stays and is marked
"dictionary not installed".

## Settings

```sh
offlinegloss config get <KEY>
offlinegloss config set <KEY> <VALUE>      # empty value resets catalog_url / data_dir
```

| Key | Values | Default |
|---|---|---|
| `history.enabled` | `true` / `false` | `true` |
| `output.color` | `auto` / `always` / `never` | `auto` |
| `catalog_url` | `https://…` (plain `http://` only for localhost) | `dicts-latest` release |
| `data_dir` | absolute path | platform data directory |

## Scripting examples

```sh
offlinegloss --json lookup книгами | jq -r '.hits[0].entry.headword'      # книга
offlinegloss --json dict list | jq -r '.dictionaries[] | select(.enabled) | .id'
offlinegloss --json history list --limit 10 | jq -r '.items[].query'
```
