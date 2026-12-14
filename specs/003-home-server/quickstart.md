# Quickstart: validating the home server

Two machines on one network: **S** (server, with models and dictionaries) and **C** (client).
Contracts: [http-api.md](contracts/http-api.md), [mcp-tools.md](contracts/mcp-tools.md),
[cli.md](contracts/cli.md).

## 1. Automated checks (CI gate)

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace      # router, contract (own engine + fake Ollama), CLI, MCP, api.md examples
cargo build -p offlinegloss-cli --no-default-features   # client + MCP without local inference
```

## 2. Story 1: a stronger machine's model from another computer

On S:

```sh
offlinegloss serve --listen 0.0.0.0:7737
offlinegloss server token          # copy it
```

On C:

```sh
offlinegloss config set remote.url http://<S-address>:7737
offlinegloss config set remote.token <TOKEN>
offlinegloss server check
offlinegloss translate --to zh "Я читаю книгу."
offlinegloss explain книгами --context "Он пришёл домой с книгами."
```

| Step | Expected |
|---|---|
| `serve` | address, engine and models, dictionaries, token hint; no model loaded yet |
| `server check` | reachable, token accepted, models with roles |
| `translate` | streams; header ends `@ <S-address>:7737`; same text as `translate` on S |
| `explain` | dictionary entries and explanation from S |
| Ctrl-C during a long translation on C | output stops; S log shows the request ended `499` within 1 s (SC-005) |
| stop S, `translate` on C | unreachable message within 5 s, exit 6 (SC-006); `explain` shows C's local entries |
| wrong token | exit 2 with the hint |
| `history list` on C | items `via <S-address>:7737`; S has no history entries for them |
| first-word time on C vs. on S | at most 0.5 s more (SC-003) |
| `lookup` through `curl` during a translation | answers in under 0.5 s (SC-004) |

## 3. Story 2: the HTTP API

Run every example in `docs/api.md` with curl against S (SC-002), including `"stream": true`
and an `Accept: text/event-stream` request. Two parallel long translations: the second gets
`busy` after 10 s with `Retry-After`. A request with `-H "Origin: http://example.com"` gets
`403 forbidden`, with or without the token.

## 4. Story 3: MCP

Claude Code:

```sh
claude mcp add offlinegloss -- offlinegloss mcp
```

GitHub Copilot (VS Code, `.vscode/mcp.json`):

```json
{ "servers": { "offlinegloss": { "command": "offlinegloss", "args": ["mcp"] } } }
```

| Step | Expected |
|---|---|
| ask the assistant to list OfflineGloss tools | lookup, suggest, translate, explain, info |
| "look up книгами with OfflineGloss" (network off) | dictionary entries (SC-008) |
| "translate 'Я читаю книгу.' to Chinese with OfflineGloss" | same text as the CLI |
| MCP over HTTP: register `http://<S-address>:7737/mcp` with header `Authorization: Bearer <TOKEN>` | the same tools work through S |

## 5. Story 4: Ollama

```sh
ollama pull <model>
offlinegloss serve --engine ollama --ollama-model <model>
```

Repeat §2 checks; `server check` shows `Engine: ollama`. Stop Ollama: translate → exit 6 with
"engine unavailable"; `lookup` still works (SC-009 manual part).

## 6. Privacy

After §2–§5, search S's data directory and the server log for the texts used: no matches
(SC-007; also automated).
