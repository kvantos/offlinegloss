# Data Model: Offline Dictionary Lookup (001)

Two kinds of storage (see [research.md](research.md) R2):
1. **Dictionary files** `<data>/dictionaries/<id>.ogdict` — one SQLite file per dictionary,
   read-only at runtime.
2. **User database** `<data>/user.db` — registry of installed dictionaries, history, favorites.
   Plus optional `config.toml`.

```
<data>/
├── user.db
├── catalog.cache.json          # last fetched catalog (offline listing)
└── dictionaries/
    ├── cc-cedict.ogdict
    ├── wikt-en-ru.ogdict
    └── .partial/               # in-progress downloads / imports (*.part, *.tmp)
```

## 1. `.ogdict` file (format_version 1)

### `meta` (key TEXT PRIMARY KEY, value TEXT NOT NULL)

| key | example | rules |
|---|---|---|
| `format_version` | `1` | reader refuses unknown major version |
| `id` | `wikt-en-ru` | `[a-z0-9-]{2,64}`, unique among installed dictionaries |
| `name` | `Russian–English (Wiktionary)` | non-empty |
| `version` | `2026.11.20` | catalog dicts: source date; imported: `imported-<date>` |
| `source_langs` | `ru` | comma list of `zh`/`en`/`ru` (imported: may be `und`) |
| `target_langs` | `en` | same |
| `origin` | `catalog` \| `stardict` | |
| `license`, `attribution`, `source_url` | `CC BY-SA 4.0`, … | required for catalog dicts |
| `entry_count` | `412345` | equals `COUNT(*)` of entries |
| `built_at` | `2026-11-20` | deterministic (source date) |

### `entries`

| column | type | notes |
|---|---|---|
| `id` | INTEGER PK | stable within a file version |
| `headword` | TEXT NOT NULL | display form (e.g. `книга`, `图书馆`) |
| `variants` | TEXT NULL | JSON array of alt display forms (e.g. traditional `圖書館`) |
| `pron` | TEXT NULL | display pronunciation (`tú shū guǎn`, `кни́га`, IPA) |
| `pos` | TEXT NULL | normalized: noun, verb, adj, adv, pron, num, prep, conj, particle, phrase, … |
| `body_format` | TEXT NOT NULL | `structured` \| `html` \| `text` |
| `body` | TEXT NOT NULL | `structured`: JSON (below); `html`/`text`: StarDict article |

`structured` body JSON:
```json
{ "senses": [ { "gloss": "book", "tags": ["inanimate"],
                "examples": [ { "text": "Я читаю книгу.", "translation": "I am reading a book." } ] } ],
  "notes": "optional free text (etymology/usage)" }
```

### `keys` — search index

| column | type | notes |
|---|---|---|
| `key` | TEXT NOT NULL | normalized (R3); pinyin keys are toneless, no spaces |
| `kind` | INTEGER NOT NULL | 0 headword, 1 variant, 2 inflected form, 3 pinyin |
| `entry_id` | INTEGER NOT NULL → entries.id | |
| `form` | TEXT NULL | original form for kind 2 (e.g. `книгами`), shown as "matched form" |
| `form_tags` | TEXT NULL | e.g. `instrumental plural` |

Indexes: `CREATE INDEX keys_key ON keys(key, kind)`. Prefix search uses the same index.

**Validation (on install/import, before activation)**: `format_version` known; required meta
present; `id` matches the catalog item (catalog installs); `entry_count` matches; `PRAGMA
integrity_check` = `ok` (quick check for large files).

## 2. `user.db`

### `dictionaries` (installed registry)

| column | type | notes |
|---|---|---|
| `id` | TEXT PK | = `.ogdict` meta id |
| `file` | TEXT NOT NULL | file name inside `dictionaries/` |
| `origin` | TEXT NOT NULL | `catalog` \| `stardict` |
| `version` | TEXT NOT NULL | |
| `enabled` | INTEGER NOT NULL DEFAULT 1 | FR-010 |
| `position` | INTEGER NOT NULL | display/ranking order, 0-based, unique |
| `installed_at` | TEXT NOT NULL | RFC 3339 |

Name/languages/license are read from the `.ogdict` `meta` (single source of truth).
On startup, registry rows whose file is missing are reported and pruned; unregistered `.ogdict`
files are ignored (never auto-enabled).

### `history`

| column | type | notes |
|---|---|---|
| `query_key` | TEXT PK | normalized query + `|` + lang (dedup key, scenario 4.2) |
| `query` | TEXT NOT NULL | last raw query text |
| `lang` | TEXT NOT NULL | detected or forced: `zh`/`en`/`ru`/`und` |
| `first_at`, `last_at` | TEXT NOT NULL | RFC 3339 |
| `count` | INTEGER NOT NULL | ≥ 1 |

Only successful lookups (≥ 1 result) are recorded; nothing is recorded when
`history.enabled = false` or `--no-history` is given.

### `favorites`

| column | type | notes |
|---|---|---|
| `id` | INTEGER PK | |
| `query` | TEXT NOT NULL | the word as the user starred it |
| `lang` | TEXT NOT NULL | |
| `dict_id` | TEXT NULL | set when a specific entry was starred |
| `headword` | TEXT NULL | with `dict_id` identifies the entry (stable across dict updates) |
| `added_at` | TEXT NOT NULL | |

Unique on `(query, lang, dict_id, headword)`. Clearing history never touches favorites
(scenario 4.3). Favorites pointing to a removed dictionary are kept and shown as "dictionary not
installed".

### `schema_version` — single-row table; migrations are applied in order at open.

## 3. `config.toml` (optional)

```toml
data_dir = "/custom/path"            # optional override (R8)
catalog_url = "https://…/catalog.json"

[history]
enabled = true

[output]
color = "auto"                        # auto | always | never
```

## 4. Catalog (`catalog.json`, format 1)

See [contracts/catalog.schema.json](contracts/catalog.schema.json). One `CatalogItem` per
dictionary: `id, name, version, source_langs, target_langs, entries, download_size,
installed_size, sha256, url, license, attribution, source_url, description`.

## 5. State transitions

### Catalog install / update

```
NotInstalled ──install──▶ Downloading ──(206/200 stream to .part)──▶ Downloaded
     ▲                       │ interrupted: .part kept (resume later)
     │                       ▼
     │                    Failed(network)
Downloaded ──sha256 ok──▶ Decompressing ──▶ Validating ──ok──▶ Activating ──▶ Installed
     │ sha256 mismatch → delete .part → Failed(integrity)      │ invalid → delete tmp → Failed(data)
Installed ──catalog has newer version──▶ UpdateAvailable ──update──▶ (same path; old file
replaced by atomic rename only after Validating ok; registry row keeps enabled/position)
Installed ──remove──▶ NotInstalled (file deleted, row deleted)
```

### StarDict import

```
Selected(.ifo) → Parsing(ifo/idx/syn/dict) → Writing(tmp .ogdict) → Validating → Activating
any failure → tmp deleted, nothing registered (scenario 3.3)
id already installed → interactive confirm / --replace, else Refused (scenario 3.4)
```

## 6. Core domain types (Rust, sketch)

```rust
pub enum Lang { Zh, En, Ru }
pub struct LookupQuery { pub text: String, pub lang: Option<Lang>, pub limit: usize }
pub enum MatchKind { Exact, Normalized, Variant, Form { form: String, tags: Option<String> }, Pinyin, Prefix }
pub struct EntryHit { pub dict_id: String, pub dict_name: String, pub entry: Entry, pub matched: MatchKind }
pub struct LookupResult { pub query: String, pub detected_lang: Option<Lang>,
                          pub hits: Vec<EntryHit>, pub suggestions: Vec<String> }  // suggestions when hits empty
pub struct Entry { pub headword: String, pub variants: Vec<String>, pub pron: Option<String>,
                   pub pos: Option<String>, pub body: EntryBody }
pub enum EntryBody { Structured { senses: Vec<Sense>, notes: Option<String> }, Html(String), Text(String) }
```
These types are serde-serializable; the CLI `--json` output is exactly their serialization
(see [contracts/cli.md](contracts/cli.md)) and will be reused as server wire types in 003.
