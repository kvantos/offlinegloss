# Contract: MCP tools

Served by `offlinegloss mcp` (stdio) and by `offlinegloss serve` at `/mcp` (streamable HTTP,
bearer token, browser protection as in [http-api.md](http-api.md)). Server name `offlinegloss`, version = the program version. Protocol revision(s):
those of the pinned `rmcp` version, settled by spike S1 (research R8).

Each tool returns `structuredContent` = the HTTP API response for the same request
([http-api.md](http-api.md)) and one `text` content item, a short rendering for the host to
show. Errors: a result with `isError: true`, `structuredContent: {"error": {"code",
"message"}}` and the message as text (FR-023); protocol errors only for malformed JSON-RPC.

| Tool | Input (JSON Schema, summarized) | Result |
|---|---|---|
| `lookup` | `{ q: string (1–200 chars), lang?: "zh"\|"en"\|"ru", limit?: 1–50 }` | `/v1/dict/lookup`; text: entries as `lookup` prints them |
| `suggest` | `{ q: string, lang?: …, limit?: 1–50 }` | `/v1/dict/suggest`; text: one suggestion per line |
| `translate` | `{ text: string (≤ 10,000 chars), to: lang, from?: lang, model?: string }` | `/v1/translate` (non-streaming); text: the translation, then `(model, reason)` |
| `explain` | `{ word: string (≤ 100), context?: string (≤ 1,000), lang?: lang, from?: lang, model?: string }` | `/v1/explain`; text: dictionary entries then the explanation as `explain` prints it |
| `info` | `{}` | `/v1/info`; text: engine, models, dictionaries |

Tool descriptions (shown to the AI host) say what each tool is for, e.g. `lookup`: "Look up a
Chinese, English or Russian word in the user's offline dictionaries (CC-CEDICT, Wiktionary).
Finds inflected forms (книгами → книга) and pinyin without tones (tushuguan → 图书馆)."

Annotations: all tools `readOnlyHint: true`, `openWorldHint: false`; `translate` and `explain`
are slow (seconds); they send progress notifications when the host gives a progress token,
and stop when the host cancels the request.

Backend: `offlinegloss mcp` uses the same backend choice as the CLI (local, or `remote.url`
unless started with `--local`); `serve`'s `/mcp` uses the server's own backend. With a local
backend, `offlinegloss mcp` runs generations one at a time through the same worker as the
server (research R3): a second translate/explain call waits, then gets a `busy` error result.

Later features add tools (`check_text` for 008, `find_phrases` for 009) without changing these.
