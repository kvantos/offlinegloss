# Contract: dictionary catalog addition

[001's catalog](../../001-dictionary-lookup/contracts/catalog.schema.json) gains one optional item
field. Older builds ignore it (no `deny_unknown_fields`), so the catalog format stays 1.

| Field | Rules |
|---|---|
| `kind` | `dictionary` (default when absent) or `thesaurus`; another value reads as "other", and `dict catalog` hides such items (a later kind does not break this build) |

New item, built by `dictbuild` (R2):

```json
{ "id": "oewn-en", "kind": "thesaurus", "name": "English thesaurus (Open English WordNet)",
  "source_langs": ["en"], "target_langs": ["en"],
  "license": "CC BY-SA 4.0",
  "attribution": "Open English WordNet (CC BY 4.0), based on Princeton WordNet (WordNet License); inflected forms from Wiktionary contributors (CC BY-SA 4.0)",
  "source_url": "https://en-word.net/" }
```

`dict list` and `dict info` show the kind. `lookup` and spelling (008) use only items of kind
`dictionary`; an older build that installs `oewn-en` sees an English–English dictionary of
definitions, which is harmless.
