# Contract: HTTP API v1 additions

Adds to [008's API](../../008-writing-assistant/contracts/http-api.md). Nothing existing changes;
an old client that sends none of the new fields gets exactly the 008 answer for texts up to 10,000
characters. Token, browser protection, body limit and error codes as before. Positions are Unicode
characters, as in 008.

## `GET /v1/info`

Gains `"features": ["write_long", "write_only", "write_sections"]`; `info.operations` gains
`write_sections`. A server without `features` is older than 010.

## `POST /v1/write/check`

New optional request fields:

```json
{ "text": "…", "parts": ["rules", "model"], "intent": "report",
  "only": ["spelling", "grammar"], "sections": [3, "Cloud costs"], "stream": true }
```

| Field | Rules |
|---|---|
| `text` | 1–100,000 characters with rules only; 1–30,000 with the model part (was 10,000) |
| `only` | categories to run; unknown name: `invalid_input` listing the known ones |
| `sections` | numbers or headings, see [data-model.md](../data-model.md) §2; no match or an ambiguous heading: `invalid_input`, message with the list; the chosen sections together: at most 30,000 characters with the model part |

`summary` gains (data-model §4):

```json
"summary": { "…": "as in 008",
  "not_run": [ { "check": "missing_part", "reason": "whole_text" } ],
  "sections": [ { "number": 3, "heading": "Billing system", "start": 4210, "end": 5170 } ],
  "not_read": [ { "number": 9, "heading": "Audit", "check": "grammar", "reason": "unreadable" } ] }
```

Findings keep their places in the whole text, also when sections were chosen. Model findings of tone
and grammar in a long text also carry `"section": 7` (absent otherwise).

### Stream events (with `"stream": true`)

Two new events between `meta` and `done`; clients ignore unknown events (003 rule).

```
event: plan
data: {"requests":89,"parts":15,"checks":["intent","frame","tone","pairs","grammar"],"estimate_secs":1260}

event: progress
data: {"done":34,"requests":89,"check":"grammar","section":7,"remaining_secs":720}
```

`findings` events as in 008, one per finished request.

### Waiting on a shared server

During a check with the model part, other requests are served between two model requests of the
check (FR-023). They get `busy` only when something that is not a check request holds the model
longer than `server.queue_wait_secs`. A client that closes the connection stops its check before
the next model request (FR-024).

## `POST /v1/write/sections`

Instant; never waits for the model.

```json
{ "text": "# Annual report 2026\n\n…" }
```

```json
{ "chars": 24033, "sections": [
    { "number": 0, "heading": "", "start": 0, "end": 212, "chars": 212 },
    { "number": 1, "heading": "Response times", "start": 212, "end": 1692, "chars": 1480 } ] }
```

`text`: 1–100,000 characters.

## Errors (data-model §7)

A request that does not fit the model's context: `invalid_input`, "the text is too long for the
model's context (N of M tokens)". With Ollama older than the checks of research R7:
`engine_unavailable`, "Ollama on the server is too old for long texts; update it".
