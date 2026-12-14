# Contract: CLI changes (003)

Exit codes as in 001/002 (0 ok, 1 not found, 2 usage, 3 network, 4 data, 6 model needed,
7 memory, 130 cancelled). Server error codes map to them as in research R5.

## `offlinegloss serve`

```
offlinegloss serve [--listen <ADDR:PORT>]... [--engine local|ollama] [--ollama-url <URL>]
                   [--ollama-model <NAME>] [--ollama-translate-model <NAME>]
                   [--queue-wait <SECS>] [--no-auth] [--quiet]
```

Flags override the `server.*` settings. Startup output (stderr):

```
OfflineGloss server 0.1.0, API v1
Listening on http://127.0.0.1:7737 (this machine only; use --listen 0.0.0.0:7737 for the home network)
Engine: local · translation: madlad400-3b-q4km · explanations: gemma-4-e2b-q4km · zh: qwen3.5-4b-q4km
Dictionaries: cc-cedict, wikt-en-ru
Token: run `offlinegloss server token` to show it
MCP: http://127.0.0.1:7737/mcp
```

Then one log line per request (research R14), e.g.
`2026-12-15T10:02:11Z translate 200 1840ms qwen3.5-4b-q4km`. Ctrl-C stops within a few
seconds, exit 0.

Errors: port in use → exit 4 `cannot listen on 127.0.0.1:7737: address in use`;
`--no-auth` with a non-loopback address → exit 2; `--engine ollama` without a model → exit 2;
no model and no Ollama → starts, with `note: no model installed; translate and explain will
answer "model_needed"`.

## `offlinegloss server token [--new]`

Prints the token (stdout, nothing else). `--new` writes a new one and prints it, then on stderr:
`Restart running servers to use the new token.`

## `offlinegloss server check [<URL>] [--token <T>]`

Default URL/token from `remote.*`.

```
Server:       http://192.168.1.20:7737 (OfflineGloss 0.1.0, API v1)
Token:        accepted
Engine:       local
Models:       gemma-4-e2b-q4km (explain, translate), qwen3.5-4b-q4km (zh)
Dictionaries: cc-cedict, wikt-en-ru
Operations:   lookup, suggest, translate, explain
```

Unreachable → exit 3 `server http://…:7737 is unreachable: <reason>`; wrong token → exit 2
`the server refused the token: run \`offlinegloss server token\` on the server and set it with
\`offlinegloss config set remote.token <TOKEN>\``. `--json`: the `/v1/info` object plus
`"url"`, `"reachable"`, `"token_accepted"`.

## `translate` / `explain` with a server

New options: `--server <URL>`, `--token <T>`, `--local`. With `remote.url` set (or `--server`)
and without `--local`, both run on the server.

- Header: `ru → zh · qwen3.5-4b-q4km (zh) @ 192.168.1.20:7737`; explanations
  `── AI explanation (gemma-4-e2b-q4km @ 192.168.1.20:7737) ──`.
- `--json` gains `"server": "192.168.1.20:7737"` (null for local) and, also locally, `"notes"`
  (the 007 fallback notes, as in the API).
- Notes from the server print as `note: …` on stderr, as for local requests.
- `--model`, `--force-load` and `--threads` are sent along / ignored: `--model` is passed to the
  server; `--force-load` and `--threads` are local-only and refused with `--server` (exit 2).
- Unreachable: `error: server http://…:7737 is unreachable; translating needs the server or a
  local model (use --local)` exit 6. `explain` prints the local dictionary entries first.
- `busy` → exit 6 `error: the server is busy; try again in 5 seconds`.
- An older server without the operation → exit 6 `error: the server at <url> (OfflineGloss
  <version>) does not offer <operation>; update OfflineGloss on the server` (research R10).
- With a server set, `lookup` and `suggest` still use the local dictionaries (FR-025).
- Plain `http://` to a non-loopback host: once per run `warning: the connection to <host> is not
  encrypted; the token and your text can be read on the network (see docs/server.md)`.
- `translate -i` keeps the server for the whole session; `:unload` is local-only and says so.

## `offlinegloss mcp [--local] [--server <URL>] [--token <T>]`

Runs the MCP server on stdin/stdout ([mcp-tools.md](mcp-tools.md)); logs go to stderr only.
Exits 0 when stdin closes.

## `history`

`history list` and `history show` add `via 192.168.1.20:7737` for items made on a server; JSON
adds `"server"` (null for local).

## `config`

New keys: data-model §1. `config get remote.token` prints `(set)` instead of the token unless
`--reveal` is given.
