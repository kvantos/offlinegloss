# Contract: HTTP API v1

The basis for `docs/api.md` (which adds runnable curl examples, research R12). Base URL
`http://127.0.0.1:7737` by default. All bodies are JSON (UTF-8); POST requests MUST send
`Content-Type: application/json`. Every path except `GET /v1/health` needs
`Authorization: Bearer <token>`. Request bodies are limited to 256 KiB (text limits: research
R5 and the fields below).

Requests from web pages are refused with `403 forbidden` (research R6): any request with an
`Origin` header, and with `--no-auth` any request whose `Host` is not `127.0.0.1`, `localhost`
or `[::1]`. The server sends no CORS headers.
Within v1 only additive changes: clients MUST ignore unknown fields and unknown SSE events.

## `GET /v1/health` (no token)

```json
{ "status": "ok", "server_version": "0.1.0", "api_version": 1 }
```

## `GET /v1/info`

```json
{
  "server_version": "0.1.0", "api_version": 1,
  "engine": { "kind": "local" },
  "models": [
    { "id": "gemma-4-e2b-q4km", "name": "Gemma 4 E2B (4-bit)", "kind": "general",
      "roles": ["explain", "translate"] },
    { "id": "qwen3.5-4b-q4km", "name": "Qwen3.5 4B (4-bit)", "kind": "general",
      "roles": ["lang:zh"] }
  ],
  "languages": ["zh", "en", "ru"],
  "dictionaries": [
    { "id": "cc-cedict", "name": "CC-CEDICT Chinese–English", "langs": ["zh", "en"],
      "license": "CC BY-SA 4.0", "entries": 125552 }
  ],
  "operations": ["lookup", "suggest", "translate", "explain"]
}
```

With Ollama: `"engine": {"kind": "ollama", "url": "http://127.0.0.1:11434"}` and `models` lists
the configured Ollama model(s) with `"kind": "general"` and roles `explain` / `translate`
(language rules do not apply, research R9). `operations` never lists `info` and `health`, which
every server offers.

## `GET /v1/dict/lookup?q=<text>[&lang=zh|en|ru][&limit=N]`

`q` 1–200 characters; `limit` 1–50, default 10. Response = `offlinegloss lookup --json`:

```json
{ "query": "книгами", "detected_lang": "ru",
  "hits": [ { "dict_id": "wikt-en-ru", "dict_name": "Russian–English (Wiktionary)",
              "matched": "form", "entry": { "headword": "книга", "…": "…" } } ],
  "suggestions": [] }
```

## `GET /v1/dict/suggest?q=<prefix>[&lang=…][&limit=N]`

`q` 1–200 characters; `limit` 1–50, default 10.

```json
{ "prefix": "кни", "suggestions": ["книга", "книжка", "книжный"] }
```

## `POST /v1/translate`

```json
{ "text": "Я читаю книгу.", "to": "zh", "from": "ru", "model": null, "stream": false }
```

`text` 1–10,000 characters. `from` optional (detected); `model` optional (like `--model`; must
be installed on the server, else `not_found`). Response (= `translate --json`, which gains
`notes` in this feature):

```json
{ "text": "我在读书。", "from": "ru", "to": "zh", "detected": true,
  "model": "qwen3.5-4b-q4km", "model_reason": "lang:zh", "notes": [], "parts": 1, "ms": 1840 }
```

Streaming (`"stream": true` or `Accept: text/event-stream`):

```
event: meta
data: {"model":"qwen3.5-4b-q4km","model_reason":"lang:zh","notes":[],"detected_from":"ru"}

event: delta
data: {"text":"我在"}

event: delta
data: {"text":"读书。"}

event: done
data: {"text":"我在读书。","from":"ru","to":"zh", "…": "…"}
```

When the model must be loaded first, `status` events follow `meta`:
`{"state":"loading","model":"…","progress":0.4}` and then `{"state":"loaded","model":"…"}`.

## `POST /v1/explain`

```json
{ "word": "книгами", "context": "Он пришёл домой с книгами.", "lang": "en",
  "from": null, "model": null, "stream": false }
```

`word` 1–100 characters, `context` up to 1,000. `lang` = language of the explanation (default
the server's `explain.lang`). Response (= `explain --json`, which gains `notes` in this
feature):

```json
{ "word": "книгами", "context": "Он пришёл домой с книгами.", "lang": "en", "from": "ru",
  "model": "gemma-4-e2b-q4km", "model_reason": "active", "notes": [],
  "dictionary": [ { "dict_id": "wikt-en-ru", "…": "…" } ], "backed_by_dictionary": true,
  "explanation": { "lemma": "книга", "pos": "noun", "senses": ["book"], "…": "…" } }
```

`explanation` is either the structured object or `{"text": "…"}` (unstructured, 002).
Streaming: `dictionary`, `meta`, `status`… (when the model loads), then `done` (research R4).

## Errors

```json
{ "error": { "code": "busy", "message": "the model is busy with another request; try again in 5 seconds", "retry_after": 5 } }
```

Codes and statuses: research R5. `busy` sets `Retry-After` and `retry_after` (seconds; absent
for other codes). In a stream, the last event is
`event: error` with the same object as `error`.

## `POST /mcp` (and `GET /mcp` where the MCP transport uses it)

The MCP streamable HTTP endpoint ([mcp-tools.md](mcp-tools.md)); same bearer token.

## Compatibility rules

- New operations appear in `info.operations` and as new paths (`/v1/write/check` for 008, …).
- New request fields are optional; new response fields and SSE event names may appear.
- A server never removes or renames a field, code or event within v1.
