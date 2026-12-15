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

**Outcome (T040, 2026-12-15, 16 GB CPU laptop, release build, one machine):** S was
`serve --listen 127.0.0.1:7739` on the T030 data dir; C was a second data dir and config on
the same laptop (a copy of the dictionaries, its own history). Gemma 4 E2B, S's active model,
does not fit in memory here (T030), so C passed `--model qwen3.5-2b-q4km` (sent along to S).
A second physical machine was not used: the network part (connect timeout, plain-http warning)
is covered by `crates/cli/tests/server_client.rs`.
- `config set remote.token …` saved C's `config.toml` with mode 0600; `config get remote.token`
  printed `(set)`.
- `server check`: reachable, `Token: accepted`, `Engine: local`, `Models: gemma-4-e2b-q4km
  (explain, translate)`, both dictionaries, all four operations. Only models with a role are
  listed; the installed Qwen is not.
- `translate --to zh "Я читаю книгу."` streamed 我正在看书。 with the header `ru → zh ·
  qwen3.5-2b-q4km @ 127.0.0.1:7739`; the first run showed `Loading qwen3.5-2b-q4km…` from S's
  `status` events.
- `explain книгами --context …` printed S's dictionary entries (книгами → книга, Wiktionary),
  then `── AI explanation (qwen3.5-2b-q4km @ 127.0.0.1:7739) ──` and a structured
  explanation (24.7 s on S).
- SC-003, model loaded: first word 1.08–1.15 s on C against 1.06 s for the first `delta`
  with curl straight at S, so the client adds under 0.1 s over loopback.
- Ctrl-C during a long translation: C exited 130 with `[cancelled]` at once; S logged
  `translate 499` immediately (SC-005).
- Wrong token: exit 2 with the `server token` / `config set remote.token` hint; S logged
  `translate 401`.
- `history list` on C: the four items made on S end with `via 127.0.0.1:7739`; S still had
  its 2 earlier items and nothing new (FR-027).
- S stopped (SIGTERM, "Server stopped."): `translate` exit 6 with `server … is unreachable;
  translating needs the server or a local model (use --local)` in 0.01 s; `explain книгами`
  showed C's local entries and exit 6; `lookup` still answered from C's dictionaries;
  `server check` exit 3 `… is unreachable: Connection refused (os error 111)` (SC-006).
- Found while testing: a token starting with `-` was read as an option (`--token -x…`,
  `config set remote.token -x…`). New tokens never start with `-`, and `--token` accepts
  values that start with a hyphen.

## 3. Story 2: the HTTP API

Run every example in `docs/api.md` with curl against S (SC-002), including `"stream": true`
and an `Accept: text/event-stream` request. Two parallel long translations: the second gets
`busy` after 10 s with `Retry-After`. A request with `-H "Origin: http://example.com"` gets
`403 forbidden`, with or without the token.

**Outcome (T030, 2026-12-14, 16 GB CPU laptop, release build, one machine; data dir with
Gemma 4 E2B as the active model, Qwen3.5 2B and others installed; CC-CEDICT and Wiktionary
ru–en):**
- `serve --listen 127.0.0.1:7739` printed the banner (address with the home-network hint,
  `Engine: local · translation: gemma-4-e2b-q4km · explanations: gemma-4-e2b-q4km`,
  dictionaries, token hint); no model was loaded at start. The token file was created with
  mode 0600.
- `health`, `info`, `lookup` (книгами → книга, form match), `suggest` (кни → 10 headwords)
  answered as in `docs/api.md`.
- The first `translate` with the active model got `503 memory` ("needs about 5.1 GB, 3.6 GB
  available … such as 'qwen3.5-2b-q4km'"): the server's memory check works like the CLI's.
  The rest of the check used `"model": "qwen3.5-2b-q4km"` (`model_reason` `explicit`).
- `translate` Я читаю книгу. → 我正在看书。 in 2.5 s including the model load. `"stream": true`
  sent `meta`, keep-alive comments, one `delta` per token, `done`; the `Accept:
  text/event-stream` request streamed the same way. `explain книгами` with context gave a
  structured explanation backed by the dictionary in 23 s.
- Two long translations at once: the second got `503 busy` after 10.0 s with `Retry-After: 5`;
  the first finished (106 s). A lookup during the generation took 4 ms (SC-004).
- `Origin: http://example.com` → `403 forbidden` with the token and on `/v1/health`.
- A client giving up mid-request (streamed and plain) is logged `translate 499`. During token
  generation the model is free again 0.08 s later; while the engine still reads a long prompt
  (before the first token), about 0.95 s later, because llama.cpp's prompt processing checks
  the cancel flag less often (002 engine behavior; within SC-005's 1 s).
- `kill -TERM` stopped the server in 0.3 s with exit 0 ("Server stopped.").
- The log had one line per request (time, operation, status, duration, model) and no request
  text; the texts used were found nowhere under the data dir (SC-007).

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

**Outcome, protocol level (2026-12-15, same laptop and data dir as T030/T040, release build;
a script acting as the host, no AI host yet):**
- stdio, `offlinegloss mcp`: `initialize` answered `offlinegloss 0.1.0`, protocol
  2025-11-25; `tools/list` gave the five tools. `lookup книгами` (form match) and `lookup
  tushuguan` (图书馆, toneless pinyin) answered at once. `translate` with
  `qwen3.5-2b-q4km` gave 我正在看书。 in 2.6 s including the load, the text ending `(qwen3.5-2b-q4km,
  explicit)`; without `model`, the active Gemma got the `memory` error result. `explain
  книгами` with context: dictionary entries, then a structured explanation (26 s). `info`
  listed engine, models and dictionaries. Closing stdin: exit 0; stderr stayed empty.
- Progress: the first run sent a notification for every load callback (hundreds, mostly the
  same percentage). Fixed: load and text progress at most every 250 ms and never the same
  message twice; a translate call with a load now sends about five.
- HTTP, `serve` on 127.0.0.1:7739: the banner ends `MCP: http://127.0.0.1:7739/mcp`;
  `initialize` gave an `Mcp-Session-Id`; `lookup` and `translate` (我正在看书。) worked; no
  token → 401, `Origin` → 403; one log line per MCP request (`mcp 200 0ms`: the time to the
  answer's start, not the tool's run).
- SIGTERM with an MCP event stream open first took 5.2 s (the whole grace period). Fixed:
  the worker's shutdown also ends MCP sessions; now 0.16 s, exit 0
  (`crates/server/tests/mcp_http.rs` covers it).

**Outcome, Claude Code as host** (2026-12-15, Claude Code CLI headless with Haiku, Qwen 3.5 2B
active, release build):

- stdio (`claude mcp add -s local offlinegloss -- offlinegloss mcp`): listed as connected;
  lookup книгами, translate → 我正在看书。 (1.3 s), explain книгами in context. Claude sent
  translate and explain at the same time; the worker queued the second, both answered.
- HTTP (`claude mcp add --transport http … /mcp --header "Authorization: Bearer …"`):
  connected; info, suggest tushu → 图书, 图书馆, …; translate → Я читаю книгу в библиотеке.
  (1.7 s); explain 图书馆. Every request in the server log.
- SC-008: `offlinegloss mcp --local` run under `unshare -rn` (no network, only a downed
  loopback): lookup 学习 and читать and translate → Доброе утро all answered.
- Seen: the host called lookup with `word` before loading the schema; rmcp's
  ``missing field `q` `` error was enough for it to retry correctly.
- Not checked: GitHub Copilot (VS Code cannot be driven from here); left to the maintainer.

## 5. Story 4: Ollama

```sh
ollama pull <model>
offlinegloss serve --engine ollama --ollama-model <model>
```

Repeat §2 checks; `server check` shows `Engine: ollama`. Stop Ollama: translate → exit 6 with
"engine unavailable"; `lookup` still works (SC-009 manual part).

**Outcome** (2026-12-15, Ollama 0.40.17 as a system service, 15 GB machine with
about 3 GB free, release build):

- `serve --engine ollama --ollama-model dolphin3:8b`: banner `Engine: ollama
  (http://127.0.0.1:11434) · translation: dolphin3:8b · explanations: dolphin3:8b`, no warning
  (the model is there); `server check` shows `Engine: ollama (…)` and `Models: dolphin3:8b
  (explain, translate)`.
- The first translate made Ollama load the 4.9 GB model; the kernel OOM-killed Ollama while it
  loaded (journal: `Failed with result 'oom-kill'`), systemd restarted it. The client got 503
  `engine_unavailable` after 17 s; while Ollama restarted, the next requests got it at once.
  Ollama gives no message in that case, so `memory` cannot be reported.
- Found: that 503 said "Ollama … is not reachable; start it", wrong for a running Ollama that
  dropped the connection. Fixed: only a failed connect is "not reachable"; a dropped connection
  says "the connection to Ollama at … broke off; Ollama may have run out of memory or stopped
  (see its log)" (`crates/server/tests/ollama.rs` covers it).
- Then with `qwen3:1.7b` (1.4 GB, pulled for this check), `serve --engine ollama
  --ollama-model qwen3:1.7b`, `translate`/`explain --server`:
  - ru → en "I am reading a book in the library." (3.7 s, first request, loads the model);
    zh → en 1.3 s; en → zh 我正在图书馆里读一本书。 1.3 s; zh → ru 1.7 s. qwen3 is a thinking
    model: no `<think>` text came through (`think: false`).
  - explain книгами in context: structured, dictionary-backed, 27–33 s (one Ollama request,
    no retry; the model's own speed); explain 图书馆: structured, 7 s.
  - Ctrl-C during a long translation: client exit 130, server log `translate 499`, Ollama's
    log `srv stop: cancel task` in the same second.
  - `--ollama-translate-model qwen3:4b` (not pulled): banner `warning: Ollama has no model
    'qwen3:4b'; run `ollama pull qwen3:4b` on the server`; translate → exit 6 with the same
    message.
  - Ollama's `expires_at` was 30 s after the last request (`model.idle_unload_secs = 30`).
- Ollama stopped: not done with `systemctl stop` (needs sudo); seen while systemd restarted
  the OOM-killed Ollama above: requests got "Ollama … is not reachable" at once; the test with
  a closed port covers it, and dictionary lookups work without Ollama (CLI test).

## 6. Privacy

After §2–§5, search S's data directory and the server log for the texts used: no matches
(SC-007; also automated).

## End-to-end run (T055)

**Outcome** (2026-12-15, after all stories, release build, one 15 GB laptop: S = `serve` on
127.0.0.1:7739 with the T030 data dir and Qwen 3.5 2B active; C = its own data dir and config
with a copy of the dictionaries):

- §1: `cargo fmt --check`, clippy, `cargo test --workspace` (503 passed, 0 failed), the build
  without default features, and its MCP and client tests (8 + 13 passed; the new CI job
  `no-local`).
- §2: `config set remote.token` saved C's config with mode 600; `server check` correct;
  translate 我正在看书。 (2.2 s with the load) and explain книгами ran on S with `@
  127.0.0.1:7739` in the headers; wrong token → exit 2 with the hint. SC-003: first words on
  C after 1.07–1.09 s, straight from S's stream 1.06–1.09 s (C adds about 0.01 s). SC-004:
  lookups through S during a long translation 4–5 ms. SC-005: Ctrl-C → exit 130 in 0.05 s,
  S logged `translate 499`. S stopped (SC-006): translate → "server … is unreachable" in
  30 ms, exit 6; explain printed C's own entries, exit 6; `server check` exit 3. `history
  list` on C: the items `via 127.0.0.1:7739`.
- §3: the `docs/api.md` examples run in `api_doc.rs` (part of §1). `Origin` → 403 with and
  without the token. Two long translations at once: the second got 503 `busy` after 10.0 s
  with `Retry-After: 5`; the first finished (53 s).
- §4: `offlinegloss mcp` on C (server set): stderr `translations and explanations run on
  127.0.0.1:7739`; lookups at once, translate 1.3 s, explain 24.6 s, info, exit 0. `/mcp` on
  S: no token → 401; with the token `initialize` and translate (Я читаю книгу в библиотеке.).
- §5: S with `--engine ollama --ollama-model qwen3:1.7b`: `server check` `Engine: ollama
  (http://127.0.0.1:11434)`; translate from C 4.1 s; explain structured, 11.9 s.
- §6 (SC-007): the texts used are in none of S's files outside `dictionaries/`, `models/` and
  `eval/` (the eval reports of 2026-12-09/10 contain the eval set's own sentences), nor in
  either server log.
- Seen, not a 003 issue: `offlinegloss explain … 2>&1 | head -4` once exited 101: `head`
  had closed the pipe, and writing the error to stderr panicked (`eprintln!`). stdout is
  already safe against a closed pipe; stderr is not, in any command.

