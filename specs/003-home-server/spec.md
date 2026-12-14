# Feature Specification: Home Server — HTTP API and MCP for Other Apps and AI Agents

**Feature Branch**: `003-home-server`

**Created**: 2026-12-14

**Status**: Draft

**Input**: User description: "Home server for OfflineGloss, usable by other OfflineGloss apps
(desktop GUI 004, Android 005), Blossom (the maintainer's note-taking app) and AI agents (GitHub
Copilot, Claude and other MCP hosts), with all functionality kept inside OfflineGloss as a black
box. Two ways in over one core: (1) HTTP API v1 for apps — dictionary lookup and suggest,
translate, explain, server info and health; JSON, optional SSE streaming, bearer token
(auto-generated, --no-auth only on 127.0.0.1), stable error codes, busy → 503, documented in
docs/api.md with curl examples, additive-only within v1; (2) an MCP adapter exposing the same
operations as MCP tools: locally over stdio (`offlinegloss mcp`, started by the AI host, no server
or token needed) and over HTTP on the same server. `offlinegloss serve` runs with its own local
model (llama.cpp, 002/007 catalog and model roles incl. translation model and language rules) or
with Ollama as the engine. CLI `--server URL` uses the server through a remote client; when the
server is unreachable the CLI falls back to dictionary-only with a warning. Endpoints/tools for
the writing assistant (008) and phrase finder (009) are added by those features later; the
design must make that additive. Out of scope for now: an OpenAI-compatible chat endpoint,
built-in TLS (remote access via Caddy/Tailscale documented), user accounts, mDNS discovery.
Context: architecture.md §4 sketches API v1; constitution IV requires a stable documented
contract and V a shared contract test between server and remote client."

## Clarifications

### Session 2026-12-14

- Q: How should Blossom and similar tools use OfflineGloss? → A: As a black box. All
  dictionary, translation and explanation logic (prompts, models, dictionaries) stays inside
  OfflineGloss; other apps call it and never run OfflineGloss prompts themselves.
- Q: Which ways in? → A: Both an HTTP API for apps (the OfflineGloss GUI and Android app,
  Blossom, simple scripts) and MCP for AI agents (GitHub Copilot, Claude and other MCP hosts).
  Both expose the same operations and give the same results.
- Q: Also offer an OpenAI-compatible chat endpoint so other apps can use the server's model for
  their own prompts? → A: Not now. The server offers OfflineGloss's functions, not its raw
  model. It can be added later as its own feature.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Use a stronger machine's model from another computer (Priority: P1)

The user has a desktop with plenty of memory and a laptop that is slow or has too little memory
for a good model. On the desktop they run `offlinegloss serve`. On the laptop they tell
OfflineGloss the server's address and token once. From then on `translate` and `explain` on the
laptop run on the desktop's model, with the same output as locally. When the desktop is off or
unreachable, the laptop says so and still shows dictionary entries.

**Why this priority**: this is the core of a home server and the base for every other client:
the GUI (004), Android (005) and Blossom all talk to the server the same way the CLI does.

**Independent Test**: start `serve` on one machine with a model installed; on a second machine
configure the address and token; translate and explain; stop the server and repeat.

**Acceptance Scenarios**:

1. **Given** a machine with a model and dictionaries installed, **When** the user runs
   `offlinegloss serve`, **Then** it prints the address it listens on, the engine and model it
   will use, the installed dictionaries, and how to get the access token; the model is not
   loaded until the first request that needs it.
2. **Given** a server and a client configured with its address and token, **When** the user
   runs `translate --to zh "Я читаю книгу."` on the client, **Then** the translation streams on
   the client as it is produced and the header names the server and its model.
3. **Given** the same, **When** the user runs `explain книгами`, **Then** the dictionary entries
   and the AI explanation come from the server and look the same as a local explanation.
4. **Given** the server is stopped, **When** the user translates on the client, **Then** within
   a few seconds the client says the server is unreachable, translates nothing, and exits with
   the "model needed" status; `explain` still shows the client's local dictionary entries.
5. **Given** a wrong or missing token, **When** the client sends a request, **Then** the server
   refuses it and the client says the token is wrong and how to get the right one.
6. **Given** a translation is streaming from the server, **When** the user presses Ctrl-C on the
   client, **Then** output stops at once and the server stops generating for that request.
7. **Given** the client has history enabled, **When** it translates through the server,
   **Then** the translation is saved in the client's history, and the server keeps no copy.

---

### User Story 2 - Apps use OfflineGloss through a documented HTTP API (Priority: P1)

A developer (at first the maintainer, for Blossom and the OfflineGloss GUI) wants an app to look
up words, translate text and explain words through a running OfflineGloss server, without
knowing anything about its models or prompts. The API is documented with copy-and-paste
examples, works with or without streaming, and will not break when OfflineGloss adds features.

**Why this priority**: the black-box decision makes the API the only way Blossom and the other
OfflineGloss apps get these features; it must be stable and documented from the first release.

**Independent Test**: with only the documentation and a command-line HTTP client, run every
documented example against a server and get the documented responses.

**Acceptance Scenarios**:

1. **Given** a running server, **When** an app asks for health, **Then** it gets the server's
   status and API version without a token.
2. **Given** a valid token, **When** an app asks for server info, **Then** it learns the engine,
   the model(s) and their roles, the languages, the dictionaries (with licenses) and the list of
   operations this server supports.
3. **Given** a valid token, **When** an app looks up `книгами` or `tushuguan`, **Then** it gets
   the same entries `offlinegloss lookup` prints, as structured data; suggestions for a prefix
   work the same way.
4. **Given** a valid token, **When** an app requests a translation without streaming, **Then**
   it gets the full translation, the detected source language and the model used in one
   response; with streaming requested, it gets the text in pieces as it is produced and then
   the full result.
5. **Given** a valid token, **When** an app requests an explanation, **Then** it gets the
   dictionary entries and the structured explanation (or the unstructured text, marked as such),
   with or without streaming.
6. **Given** the model is busy with another request, **When** an app sends a translation,
   **Then** it is told the server is busy and when to retry, instead of waiting without limit;
   dictionary lookups are answered meanwhile.
7. **Given** a request with bad input (unknown language, text too long, empty word), **Then**
   the app gets an error with a stable code and a readable message, never a crash or a hang.
8. **Given** an app that closes the connection during a streamed answer, **Then** the server
   stops generating for it within a second.

---

### User Story 3 - AI agents use OfflineGloss as MCP tools (Priority: P2)

The user works with an AI assistant (GitHub Copilot in agent mode, Claude, or another MCP host).
They add OfflineGloss as an MCP server in the assistant's settings. The assistant can then look
up words in the user's offline dictionaries, translate text and explain words with OfflineGloss,
and later check writing (008), without the assistant knowing how OfflineGloss works.

**Why this priority**: it reaches many tools with one integration, but the apps in User Stories
1–2 come first.

**Independent Test**: register `offlinegloss mcp` in an MCP host, ask it to list the tools and
call each one; compare the results with the CLI for the same input.

**Acceptance Scenarios**:

1. **Given** OfflineGloss is installed with dictionaries, **When** an MCP host starts
   `offlinegloss mcp`, **Then** it lists the tools (lookup, suggest, translate, explain, info)
   with descriptions and input formats, and lookup works with no network, no server and no
   model.
2. **Given** a local model is installed, **When** the host calls translate or explain, **Then**
   the result matches what the CLI gives for the same input and model.
3. **Given** the client is configured to use a server, **When** the host calls translate,
   **Then** the work runs on the server, as for the CLI.
4. **Given** no model is available, **When** the host calls translate, **Then** the tool returns
   a clear "needs a model" result the host can show, and lookup keeps working.
5. **Given** a running server, **When** an MCP host connects to the server's MCP address with
   the token, **Then** it gets the same tools as over the local connection.
6. **Given** a long generation, **When** the host cancels the call, **Then** generation stops.

---

### User Story 4 - Use Ollama as the server's engine (Priority: P3)

The user already runs Ollama with models they like. They start `offlinegloss serve` with Ollama
as its engine and choose the Ollama model(s). OfflineGloss keeps its own prompts, dictionaries
and checks; only the generation runs in Ollama.

**Why this priority**: useful for people who already use Ollama, but the server's own model
covers the main use.

**Independent Test**: run `serve` with Ollama as the engine and a model name; repeat the User
Story 1 and 2 checks; stop Ollama and check the errors.

**Acceptance Scenarios**:

1. **Given** Ollama is running with a model, **When** the user starts the server with Ollama as
   the engine and that model, **Then** server info names Ollama and the model, and translate and
   explain work as with the server's own model.
2. **Given** Ollama is not running or the model is missing, **When** the server starts or a
   request arrives, **Then** the user or the app gets a clear "engine unavailable" message, and
   dictionary requests keep working.
3. **Given** Ollama as the engine, **When** an explanation is requested, **Then** it has the same
   structure as with the server's own model, or is marked unstructured when the model's answer
   cannot be read.

---

### Edge Cases

- The server starts with no model installed and no Ollama: dictionary requests work; translate
  and explain return "needs a model" with a hint, and `serve` says so at startup.
- The server starts with no dictionaries: lookup returns no entries and info lists none;
  translate still works.
- The model does not fit the server's memory at load time: the request gets a "not enough
  memory" error naming the model; the server keeps running.
- Two clients translate at the same time: one runs, the other waits a short, bounded time and
  then gets "busy" with a retry hint; neither request is lost silently.
- A client disconnects while its request waits in the queue: the request is dropped and never
  starts.
- A request is larger than the allowed size, or text exceeds the same limits as the CLI (text
  10,000 characters, word 100, context 1,000): rejected with a stable code before any work.
- The client and server have different OfflineGloss versions: the client checks the API version;
  an older client ignores unknown fields; a client that needs an operation the server lacks says
  which server version is needed.
- The address uses `https://` (behind Caddy or Tailscale): the client accepts it; plain `http://`
  to a non-local address works but the client warns once that the token travels unencrypted.
- `--no-auth` while listening on anything other than the local machine: refused at startup.
- A web page open in a browser on the server machine (or on the home network) sends requests to
  the server: refused, with or without a token, so that a page cannot use the server or read
  its answers.
- The server's token is changed while a client is configured with the old one: the client gets
  "wrong token" and the hint, not "unreachable".
- The model is unloaded after idle time; the next request reloads it, and streaming clients
  first see that the model is loading.
- The server is stopped with Ctrl-C during generation: running requests end with an error event
  or a closed connection; the server exits within a few seconds.
- An MCP host sends a tool call with missing or wrong arguments: the tool returns an error
  result that names the argument.
- A language rule or translation model on the server names a missing model: the same fallback as
  locally (007) applies, and the note reaches the client.

## Requirements *(mandatory)*

### Functional Requirements

**Server**

- **FR-001**: `offlinegloss serve` MUST run a server that offers dictionary lookup, suggestions,
  translation, explanation, server info and health to other programs over the network.
- **FR-002**: By default the server MUST listen only on the local machine; listening on other
  network interfaces MUST be an explicit choice by address and port. The address in use MUST be
  printed at startup.
- **FR-003**: The server MUST use the same dictionaries, models, model roles, language rules and
  fallbacks (002, 007) as the CLI on that machine, configured the same way; translations and
  explanations through the server MUST equal those the CLI gives for the same input, model and
  settings.
- **FR-004**: The server MUST load a model only when a request needs it, check memory before
  loading (as 002), and unload it after the configured idle time.
- **FR-005**: The server MUST run one generation at a time with its own model; further requests
  wait a short, bounded time and then get a "busy" error with a retry time. Dictionary requests
  MUST NOT wait for generation.
- **FR-006**: The server MUST stop a generation within 1 second after its client disconnects or
  cancels, and drop waiting requests whose client has gone.
- **FR-007**: The server MUST NOT store or log the text of requests or results (queries, texts,
  translations, explanations). Its log MAY contain time, operation, status, duration and model.
- **FR-008**: The server MUST be usable with Ollama as its engine instead of its own model, with
  the model(s) chosen by the user; prompts, dictionaries and output checks stay in OfflineGloss.
- **FR-009**: The server MUST stop cleanly on Ctrl-C or a termination signal within a few
  seconds, ending running requests with an error.

**Access**

- **FR-010**: Every operation except health MUST require an access token. The server MUST
  create a random token on first start, store it on the server machine readable only by the
  user, and let the user show or replace it with a CLI command.
- **FR-011**: Turning access tokens off MUST be refused unless the server listens only on the
  local machine.
- **FR-011a**: The server MUST refuse requests sent by web pages in a browser (requests that
  name a web origin, or, without a token, that use a host name other than the local machine),
  so that a web page cannot use the server or read its answers, also when tokens are off.
- **FR-012**: Wrong or missing tokens MUST get an "unauthorized" error without revealing
  whether any other part of the request was valid.
- **FR-013**: The server MUST NOT offer encryption itself; the documentation MUST describe
  remote access through a TLS proxy (Caddy) or a private network (Tailscale), and clients MUST
  accept `https://` addresses.

**HTTP API**

- **FR-014**: The HTTP API MUST be versioned (v1). Within v1, changes MUST be additive only:
  new operations, new optional request fields, new response fields. Clients MUST be able to
  learn the API version and the operations a server supports.
- **FR-015**: Translate and explain MUST work both as a single response and as a stream of
  pieces followed by the full result; the single-response form MUST be complete on its own, so
  simple clients never need streaming.
- **FR-016**: Errors MUST carry a stable code from a documented list (at least: unauthorized,
  invalid input, forbidden, not found, payload too large, needs a model, engine unavailable,
  not enough memory, busy, cancelled, internal) and a readable message; in a stream, an error MUST arrive as a final
  error event.
- **FR-017**: Fallback notes (007, e.g. a translation model that is missing) and the reason a
  model was chosen MUST reach the client in the response.
- **FR-018**: Every operation MUST be documented in `docs/api.md` with a request and response
  example that works with a command-line HTTP client; the examples MUST be checked by an
  automated test.
- **FR-019**: Operations for later features (writing assistant 008, phrase finder 009) MUST be
  addable without changing existing operations, and the server's list of supported operations
  MUST show them when present.

**MCP**

- **FR-020**: `offlinegloss mcp` MUST run an MCP server over standard input and output for an AI
  host to start, offering the tools lookup, suggest, translate, explain and info with
  descriptions and input formats. It MUST need no server, no token and no network when local
  dictionaries and models are used.
- **FR-021**: When the user has configured a server, `offlinegloss mcp` MUST send translate and
  explain to it, with the same fallback as the CLI (FR-024).
- **FR-022**: The running server MUST also offer the same MCP tools over HTTP, behind the same
  access token.
- **FR-023**: MCP tool results MUST contain the same data as the HTTP API for the same request,
  in a form an AI host can show (readable text) and use (structured data); errors MUST be tool
  error results with the stable code, not protocol failures.

**CLI as client**

- **FR-024**: The CLI MUST let the user set a server address and token once in its settings and
  override them per command; with a server set, `translate` and `explain` MUST run on the server.
  When the server cannot be reached, the CLI MUST say so, show dictionary entries where the
  command has them, translate nothing, and exit with the "model needed" status.
- **FR-025**: Dictionary lookup and suggestions in the CLI MUST keep using the local
  dictionaries, also when a server is set.
- **FR-026**: The CLI MUST offer a command that checks a server: reachable or not, token
  accepted or not, server and API version, engine, model(s) and dictionaries.
- **FR-027**: Translations and explanations made through a server MUST be recorded in the
  client's history like local ones (when history is on), with the server named as the source.
- **FR-028**: Ctrl-C in the CLI during a server request MUST stop the output at once and cancel
  the request on the server.

**Quality**

- **FR-029**: The server and the CLI's server client MUST be tested together against an
  in-process server with a scripted engine; the same test suite MUST pass with the server's own
  engine and with Ollama (both scripted in CI).
- **FR-030**: Builds without local inference MUST still be able to act as a client and run the
  MCP server with dictionaries only and with a remote server.

### Key Entities

- **Server settings**: listen address and port, access token, engine (own model or Ollama with
  its address and model names), idle unload time, queue wait limit. Kept with the machine's
  OfflineGloss settings.
- **Client server settings**: server address and token used by the CLI and `offlinegloss mcp`.
- **Operation**: one of lookup, suggest, translate, explain, info, health (later: writing check,
  phrase finding); has a request, a result, possible stream pieces and errors; the same set is
  offered over HTTP and MCP. Info and health are always present; the server's list of supported
  operations names the others.
- **Server info**: server and API version, engine, model(s) with roles and language rules,
  languages, dictionaries with licenses, supported operations.
- **Error**: stable code, readable message, optional retry time.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: Following only the documentation, the maintainer sets up a server on one machine
  and uses it from a second machine on the same network in under 10 minutes.
- **SC-002**: Every documented API example runs unchanged against a server and returns the
  documented shape (100 % of examples, checked automatically).
- **SC-003**: Over a home network, the first words of a streamed translation appear on the
  client no more than 0.5 seconds later than they would on the server machine itself.
- **SC-004**: While a translation runs, dictionary lookups through the server still answer in
  under 0.5 seconds.
- **SC-005**: After a client disconnects or presses Ctrl-C, the server stops generating within
  1 second in 20 of 20 tries.
- **SC-006**: With the server switched off, the CLI reports it within 5 seconds and still shows
  dictionary entries for `explain`.
- **SC-007**: Requests with a missing or wrong token are refused in 100 % of tests, and no
  request or result text appears in the server's files or log after a test run.
- **SC-008**: An MCP host (Claude Code or GitHub Copilot) lists the OfflineGloss tools and gets
  correct results from each of them, locally without network and through a server.
- **SC-009**: The same integration test suite passes with the server's own engine and with
  Ollama (scripted in CI), and against a real Ollama in a manual check.
- **SC-010**: A client built for this version keeps working unchanged against a server that
  has later operations added (checked with a recorded client in tests).

## Assumptions

- The server is for the user's own devices on a home network, or reached through a TLS proxy or
  private network they set up; it is not meant to be exposed to the internet directly.
- One access token per server is enough; there are no user accounts, roles or per-client
  tokens.
- Discovery is manual: the user types the address. Automatic discovery on the network is later.
- Models and dictionaries are installed and managed on the server machine with the usual CLI;
  clients cannot install or remove anything on the server.
- The server keeps no history; each client keeps its own history (FR-027).
- With a server set, the CLI does not fall back to its own local model when the server is
  unreachable (constitution III: fall back to dictionary-only); the user can run a command
  without the server explicitly.
- Running the server as a background service (for example a systemd user unit) is documented,
  not built in.
- The default port is fixed and documented; the plan picks it.
- Streaming uses a widely supported web standard that browsers and simple HTTP clients can read.
- MCP support follows the current MCP specification at planning time; the tools are plain
  request/response tools, with progress messages for long generations where the host supports
  them.
- An OpenAI-compatible chat endpoint, built-in TLS, user accounts, network discovery, and
  managing models or dictionaries remotely are out of scope.
