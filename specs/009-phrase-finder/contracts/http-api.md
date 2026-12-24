# Contract: HTTP API v1 addition

Adds one operation to [003's API](../../003-home-server/contracts/http-api.md). Nothing existing
changes; `info.operations` gains `phrase`. Token, browser protection, body limit and error codes are
as before.

## `POST /v1/phrase`

```json
{ "query": "address", "sentence": "We need to address the billing problem.",
  "kinds": [], "register": null, "parts": ["offline", "model"], "model": null,
  "all": false, "stream": false }
```

Only `query` is required. `parts` defaults to `["offline"]`: no model is loaded and the request
never waits for a running generation (FR-020). Field rules: data-model.md §1.

```json
{ "query": "address", "base_form": null,
  "groups": [
    { "kind": "synonym", "pos": "verb", "meaning": "deal with verbally or in some form of artistic expression",
      "function": null,
      "results": [ { "text": "cover", "meaning": null, "register": "unknown", "labels": [],
                     "example": null, "source": "thesaurus", "confirmed": null, "level": null,
                     "sentence": null } ] },
    { "kind": "phrasing", "pos": null, "meaning": null, "function": null,
      "results": [ { "text": "deal with", "meaning": null, "register": "neutral", "labels": [],
                     "example": null, "source": "model", "confirmed": null, "level": null,
                     "sentence": "We need to deal with the billing problem." } ] } ],
  "hidden": 3, "skipped": [],
  "model": { "id": "gemma-4-e2b-q4km", "reason": "active", "notes": [], "ms": 9100, "error": null } }
```

- With `sentence`, model results are of kind `phrasing` and carry `sentence`.
- `function` (bank groups): `{ "id": "request", "name": "Polite request" }`.
- `skipped`: e.g. `{"check":"synonyms","reason":"no thesaurus installed"}`, or `thesaurus switched
  off: oewn-en`.
- `also` (added after 009): further meanings of a model expression in the dictionary; absent when
  there are none.
- **The model part failed**: with `offline` also requested, status 200 with the offline results and
  `model.error` = `{"code","message"}`; with `["model"]` alone, the error response of 003.
- `query` not English, empty, over 200 characters, or not in `sentence`: `invalid_input`.

Streaming events: `phrases` with the offline groups (always first, before waiting for the model),
`meta`, `status`…, then `done` with the full result.

## `GET /v1/phrase/functions`

```json
{ "functions": [ { "id": "request", "name": "Polite request",
                   "description": "asking someone to do something, from direct to most polite",
                   "phrases": 8 } ] }
```

Needs no model; part of the `phrase` operation.
