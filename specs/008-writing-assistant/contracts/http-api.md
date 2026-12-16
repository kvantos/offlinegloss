# Contract: HTTP API v1 additions

Adds two operations to [003's API](../../003-home-server/contracts/http-api.md). Nothing existing
changes; `info.operations` gains `write_check` and `write_wordings`. Token, browser protection, body
limit (256 KiB) and error codes are as before.

**Positions** are counted in Unicode characters (code points) from 0, `end` exclusive, in the text
exactly as sent. Each place also carries its words in `quote`, so clients that count differently
(UTF-16, bytes) can find it.

## `POST /v1/write/check`

```json
{ "text": "Subject: Q3 figures\n\nHi Anna,\n\nCould you please send me the Q3 figures?",
  "intent": "request", "audience": "manager", "profile": null, "indirect": false,
  "parts": ["rules", "model"], "model": null, "stream": false }
```

Only `text` is required. `parts` defaults to `["rules"]`: no model is loaded and the request never
waits for a running generation. `text`: 1–100,000 characters with rules only, 1–10,000 with the
model part. Limits and categories that are off are the server's settings.

```json
{ "profile": "email", "intent": "request", "intent_proposed": false, "audience": "manager",
  "summary": { "sentences": 1, "words": 8, "grade": 0.8, "reading_secs": 3,
               "by_category": { "structure": 1, "missing_part": 2 }, "off": [], "skipped": [] },
  "findings": [
    { "id": "r1", "category": "structure", "rule": "no_closing", "origin": "rule",
      "priority": "normal", "places": [], "reason": "The email ends without a closing.",
      "suggestions": ["Best regards,", "Kind regards,"] },
    { "id": "m1", "category": "missing_part", "rule": "by_when", "origin": "model",
      "priority": "high", "places": [],
      "reason": "The text does not say by when you need it. Give an exact day, time and time zone.",
      "suggestions": ["by [day, time, time zone]"] } ],
  "main_message": { "quote": "Could you please send me the Q3 figures?", "start": 31, "end": 71,
                    "early": true },
  "tone": { "fits": true, "reason": "Polite request." },
  "model": { "id": "gemma-4-e2b-q4km", "reason": "active", "notes": [], "ms": 21400, "error": null } }
```

- `main_message`, `tone` and `model` are `null` without the model part.
- `places`: `[{ "start", "end", "quote" }]`; empty means the whole text.
- `priority`: `high`, `normal`, `low`. `origin`: `rule`, `model`.
- `category` values: data-model.md §2. Clients show unknown categories by their name.
- `skipped`: checks that did not run, e.g. `{"check":"spelling","reason":"no English–English dictionary"}`.
- **The model part failed:** with `rules` also requested, status 200 with the rule findings and
  `model.error` = `{"code","message"}`; with `["model"]` alone, the error response of 003.

Streaming events: `findings` with the rule findings (always first and before waiting for the model),
`meta`, `status`…, one `findings` per finished model request, then `done` with the full result.
`delta` is not used. `findings`: `{check, findings, …}`, where `check` is `rules`, `intent`,
`parts`, `tone`, `overlap` (reports with several sections) or `grammar` (one event per five sentences) and `findings` has only the new ones.
`rules` adds `summary`; `intent` adds `intent` and `intent_proposed`; `parts` adds `main_message`;
`tone` adds `tone`. A request whose answer cannot be read has no event; it is in `skipped`.

## `POST /v1/write/wordings`

```json
{ "text": "Could you please review the contract?", "start": 0, "end": 37,
  "problem": "It does not say by when.", "needs_fact": true, "audience": "manager", "model": null, "stream": false }
```

`text` 1–10,000 characters; `start`/`end` must lie in the text and cover at most 1,000 characters,
otherwise `invalid_input`. `problem` up to 300 characters, optional.
`needs_fact` (default false): the place lacks a fact that only the writer knows, so suggestions without
a placeholder for it are left out. Streaming events: `meta`, `status`…, `done`.

```json
{ "place": { "start": 0, "end": 37, "quote": "Could you please review the contract?" },
  "suggestions": ["Could you please review the contract by [day, time]?"],
  "model": "gemma-4-e2b-q4km", "model_reason": "active", "notes": [], "ms": 6200 }
```

`place` is the place of the request widened to whole sentences: a wording for one word often changes
the words around it. Places in more than one paragraph are refused. 0–3 suggestions, each a
replacement for the whole `place`. No operation rewrites a whole text
(FR-025).

## Compatibility

A 003 client reads the new operation names as unknown and works unchanged (`tests/compat.rs`). A
008 client checks `info.operations`; on a 003 server it says the server does not offer the writing
check, asks to update it, and keeps its local rule findings.
