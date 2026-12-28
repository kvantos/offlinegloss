# Contract: HTTP API v1 additions

Only additions (FR-019). Token, text limits and error codes as before; positions are characters. A
request body may now have 1 MiB instead of 256 KiB, because 100,000 characters take 300 KB in Chinese,
or 600 KB when a client writes them as `\u…`. The new
paths are instant and never wait for the model. Nothing is stored or logged (FR-021).

## `GET /v1/info`

`features` gains `text`, `write_paragraphs` and `write_languages`; `operations` gains
`text_structure`, `text_repair` and `text_breaks`.

## `POST /v1/text/structure`

```json
{ "text": "* Costs\n\nWe paid …", "format": "org" }
```

```json
{ "chars": 2304, "lang": "en", "looks_raw": false,
  "headings": [ { "text": "Costs", "start": 2, "end": 7 } ],
  "paragraphs": [ { "number": 1, "kind": "paragraph", "start": 9, "end": 221, "chars": 212,
    "sentences": 4, "first_words": "We paid 12 % more for cloud services", "heading": "Costs",
    "lang": "en", "assumed": false } ] }
```

`format` is optional everywhere: `plain`, `markdown` (default) or `org`.

## `POST /v1/text/repair`

```json
{ "text": "…", "format": "plain", "refuse": ["c12", "move_caption"] }
```

```json
{ "text": "…", "lang": "ru", "nothing_to_do": false,
  "counts": { "join_lines": 976, "join_word": 280 },
  "changes": [ { "id": "c1", "kind": "join_word", "certain": true, "line": 63,
    "before": "неудоб- / ства", "after": "неудобства",
    "reason": "The word was split at the end of a line." } ],
  "doubtful_lines": [ { "line": 733, "text": "сту нь", "kind": "noise",
    "reason": "The line may be noise. It stays in the text." } ] }
```

`refuse`: ids of an earlier answer for the same text, or kinds. An unknown one is `invalid_input`.

## `POST /v1/text/breaks`

```json
{ "text": "…", "paragraphs": ["4-6"] }
```

```json
{ "lang": "en", "breaks": [ { "id": "b1", "paragraph": 4, "at": 1312,
  "quote": "The developer must be fresh", "before": ["lens", "focus"],
  "after": ["developer", "bath"], "reason": "The text turns from “lens, focus” to “developer, bath”." } ] }
```

Without `paragraphs`: every solid or overlong paragraph, with the limits of an email if the text starts
with a subject line, else of a document. The client puts the blank line in.

## `POST /v1/write/check`

New optional request fields: `format`, and `paragraphs` (`[7, "3-5"]`, not together with `sections`).

New optional answer fields:

```json
{ "summary": { "lang": "ru", "assumed_paragraphs": 9, "looks_raw": true,
    "not_run": [ { "check": "spelling", "reason": "language" } ] },
  "findings": [ { "category": "long_sentence", "rule": "long_paragraph", "paragraph": 7,
    "heading": "Costs", "breaks": [ { "at": 1312, "quote": "…", "reason": "…" } ] } ] }
```

- `parts: ["rules"]` with a Russian or Chinese text now gives a result; until now it was
  `invalid_input`. With `"model"` in `parts` it stays `invalid_input`, with the message of
  [data-model §8](../data-model.md).
- `only` also takes `long_paragraph`.
- `not_read` and the event `progress` may carry `"paragraph": 7`, where the text is read by paragraph.
- `main_message` may carry `"uncertain": true` (long text without headings).
- A request without the new fields, with an English text, gets the same findings as before, and they may
  carry the new fields. One exception: in documents `long_paragraph` now means more than 200 words
  instead of more than 5 sentences.

`POST /v1/write/sections` and `/v1/write/wordings` also take `format`.

## Older servers and clients

- The client sends chosen paragraphs, and Org texts for a check or for wordings, only to a server that
  names `write_paragraphs`; else it says that the server is older.
- It sends `long_paragraph` in `only` as `long_sentence`, because servers before 011 refuse a name they
  do not know. For the model part both mean the same: nothing to ask.
- The `text …` commands never use the server, even when one is configured: like the rules of a check
  they are instant on this machine, and the text stays there. The paths are for other programs.
