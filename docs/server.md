# Home server

`offlinegloss serve` runs OfflineGloss on one machine — a desktop with enough memory, a home
server — and lets your other devices use its dictionaries and its language model: the
OfflineGloss CLI on a laptop, AI assistants through MCP, and your own scripts through the
[HTTP API](api.md). The text you translate travels only between your devices and that
machine; the server keeps no history and never writes request text to its log.

Commands and options in short are in the [command reference](cli.md#home-server). The design
is in [specs/003-home-server](../specs/003-home-server/).

## Start the server

```sh
offlinegloss serve
```

```
OfflineGloss server 0.1.0, API v1
Listening on http://127.0.0.1:7737 (this machine only; use --listen 0.0.0.0:7737 for the home network)
Engine: local · translation: gemma-4-e2b-q4km · explanations: gemma-4-e2b-q4km
Dictionaries: cc-cedict, wikt-en-ru
Token: run `offlinegloss server token` to show it
MCP: http://127.0.0.1:7737/mcp
```

It uses the models and dictionaries installed on this machine, with the same model choice
as the CLI (`model.active`, `translate.model`, language rules). After the banner it logs one
line per request: time, operation, status, duration and model, never the text:

```
2026-12-15T10:02:11Z translate 200 1840ms qwen3.5-4b-q4km
```

Ctrl-C or SIGTERM stops it within a few seconds; running requests end with an error.

- **One generation at a time.** The model translates, explains or checks a text for one request at a time.
  Other requests wait up to `server.queue_wait_secs` (10 s, `--queue-wait`) and then get
  `busy`. Dictionary lookups never wait. A writing check asks the model one request at a
  time, so a long check (minutes) does not shut others out: a translation that comes in
  meanwhile runs after the check's current request, within about a minute, and gets no
  `busy` while it waits behind one. If it loads another model, the check loads its own
  again for its next request, which costs time.
- **The model** is loaded on the first translation and unloaded after
  `model.idle_unload_secs` without one (300 s). A model too big for the free memory is
  refused with `memory`; the server keeps running.
- **No model installed:** the server still starts, dictionary lookups work, and translations
  answer `model_needed`.

## Use it from the home network

By default the server listens on `127.0.0.1` only. To reach it from other devices:

```sh
offlinegloss serve --listen 0.0.0.0:7737
```

or set it once: `offlinegloss config set server.listen 0.0.0.0:7737`. From other devices use
this machine's network address, for example `http://192.168.1.20:7737`. Allow port 7737 in
the machine's firewall if it has one.

On each client:

```sh
offlinegloss config set remote.url http://192.168.1.20:7737
offlinegloss config set remote.token <TOKEN>      # from `offlinegloss server token` on the server
offlinegloss server check
```

```
Server:       http://192.168.1.20:7737 (OfflineGloss 0.1.0, API v1)
Token:        accepted
Engine:       local
Models:       gemma-4-e2b-q4km (explain, translate)
Dictionaries: cc-cedict, wikt-en-ru
Operations:   lookup, suggest, translate, explain, write_check, write_wordings
```

From then on `translate`, `explain`, `write wordings` and `write … --ai` run on the server
(`ru → zh · gemma-4-e2b-q4km @ 192.168.1.20:7737`); `lookup` and `suggest` keep using the client's own dictionaries.
`--local` runs one command on the client's own model, `--server URL` and `--token T` use
another server for one command. When the server cannot be reached, `explain` still shows the
client's dictionary entries, nothing is translated, and the command exits 6.

**Plain `http://` is not encrypted.** On your own home network that is usually acceptable;
the client says so once per command (`warning: the connection to 192.168.1.20 is not
encrypted…`). To use the server from outside, or on a network you do not trust, put
encryption in front of it as described next. The server offers no TLS itself.

## Access from outside: Tailscale or Caddy

Keep the server on `127.0.0.1` (the default) and let one of these carry the traffic.

### Tailscale (private network, recommended)

[Tailscale](https://tailscale.com) connects your devices in a private, encrypted network.
On the server machine:

```sh
offlinegloss serve                # stays on 127.0.0.1:7737
tailscale serve --bg 7737         # https://<machine>.<tailnet>.ts.net → 127.0.0.1:7737
```

Clients in your tailnet use `https://<machine>.<tailnet>.ts.net` as `remote.url`. Only
devices in your tailnet can reach it, the certificate is a real one, and the token is still
required. (Listening on the machine's Tailscale address, `--listen 100.x.y.z:7737`, also
works; the traffic is encrypted by Tailscale, but the client cannot know that and prints the
plain-http warning.)

### Caddy (TLS proxy)

[Caddy](https://caddyserver.com) gets a certificate for a domain name and passes requests to
the server. `Caddyfile`:

```
gloss.example.org {
    reverse_proxy 127.0.0.1:7737 {
        flush_interval -1      # pass streamed answers on at once
    }
}
```

The domain must point to your router, and the router must forward ports 80 and 443 to the
Caddy machine. Then the server is reachable from the internet: the token is what protects
it, so keep it secret and replace it if it may have leaked. Clients use
`https://gloss.example.org`. For a name that is only valid at home, use `tls internal` in the
site block and install Caddy's root certificate on each client: the client trusts the
system's certificate store.

## The token

Every request except `GET /v1/health` needs `Authorization: Bearer <token>`.

- The server creates the token on first start and stores it in `<data dir>/server/token`,
  readable only by your user. `offlinegloss server token` prints it.
- `offlinegloss server token --new` replaces it. Restart running servers, then set the new
  token on every client (`offlinegloss config set remote.token <TOKEN>`).
- On clients the token is stored in `config.toml`, which is then saved readable only by your
  user. Do not put that file in a shared dotfiles repository.
- A wrong or missing token gets `unauthorized`; `server check` then exits 2 with "the server
  refused the token: run `offlinegloss server token` on the server and set it with …".
- `serve --no-auth` turns tokens off, but only while the server listens on `127.0.0.1` or
  `[::1]` alone.
- Requests from web pages in a browser are refused (`403 forbidden`), also with `--no-auth`:
  a web site you visit cannot use the server.

## Run it in the background (systemd)

On Linux, a systemd user service starts the server with your login, or at boot with
lingering. `~/.config/systemd/user/offlinegloss.service`:

```ini
[Unit]
Description=OfflineGloss home server
After=network-online.target

[Service]
ExecStart=%h/.cargo/bin/offlinegloss serve --listen 0.0.0.0:7737
Restart=on-failure

[Install]
WantedBy=default.target
```

```sh
systemctl --user daemon-reload
systemctl --user enable --now offlinegloss
loginctl enable-linger "$USER"          # keep it running without a login session
journalctl --user -u offlinegloss -f    # the request log
```

Adjust the path if `offlinegloss` is installed elsewhere, and leave out `--listen` when
Tailscale or Caddy carry the traffic.

## AI assistants (MCP)

OfflineGloss offers its dictionaries, translation and explanations to AI assistants as MCP
tools: `lookup`, `suggest`, `translate`, `explain`, `info`, and for your own English texts
`check_text`, `list_sections`, `suggest_wordings` and `find_phrases`. `text_structure`, `repair_text`
and `suggest_breaks` read English, Russian and Chinese texts: paragraphs, raw OCR text, and places for
new paragraphs. There are two ways to connect.

**On the same machine (stdio):** the assistant starts `offlinegloss mcp`. It uses this
machine's dictionaries and models, or the configured server (`remote.url`) for whatever needs
a model, exactly like the CLI. It needs no network for lookups, for the three text tools, and for
`check_text` and `find_phrases` without `ai`.

```sh
claude mcp add offlinegloss -- offlinegloss mcp         # Claude Code
```

GitHub Copilot in VS Code, `.vscode/mcp.json`:

```json
{ "servers": { "offlinegloss": { "command": "offlinegloss", "args": ["mcp"] } } }
```

**Through the server (HTTP):** register `http://<server>:7737/mcp` (or your `https://`
address) with the token:

```sh
claude mcp add --transport http offlinegloss http://192.168.1.20:7737/mcp \
  --header "Authorization: Bearer <TOKEN>"
```

```json
{
  "inputs": [
    { "type": "promptString", "id": "offlinegloss-token", "description": "OfflineGloss token",
      "password": true }
  ],
  "servers": {
    "offlinegloss": {
      "type": "http",
      "url": "http://192.168.1.20:7737/mcp",
      "headers": { "Authorization": "Bearer ${input:offlinegloss-token}" }
    }
  }
}
```

Then ask, for example, "look up книгами with OfflineGloss" or "translate this paragraph to
Chinese with OfflineGloss" or "check this email with OfflineGloss, also with AI" or "find a
more polite way to say 'send me the report' with OfflineGloss". Tool results carry readable text and the same data as the HTTP
API; errors come back as tool errors with the same codes (`model_needed`, `busy`, …).
Translations, explanations and the AI check report progress and stop when the assistant cancels.

`check_text` gives the assistant findings with reasons, not a corrected text. Without `ai` it uses only
the rules and answers at once; with `ai` a small model also reads the text, which takes about a minute
for a long email and can be wrong ([what to expect](cli.md#with-the-language-model---ai)).

`find_phrases` gives synonyms by sense and phrase bank phrases from the server's data at once
(install `oewn-en` on the server for synonyms); with `ai` the model adds phrasings, idioms,
phrasal verbs and sayings, or replacements that fit a `sentence`, in about 40 seconds. Model
results carry a meaning, and idioms no dictionary lists are marked as not confirmed.

## Ollama as the engine

If you already run [Ollama](https://ollama.com), the server can let it generate instead of
its own models. Prompts, dictionaries and output checks stay in OfflineGloss.

```sh
ollama pull qwen3:8b
offlinegloss serve --engine ollama --ollama-model qwen3:8b
```

```
Engine: ollama (http://127.0.0.1:11434) · translation: qwen3:8b · explanations: qwen3:8b
```

- `--ollama-translate-model <NAME>` uses another model for translations; `--ollama-url`
  points to an Ollama on another address. Settings: `server.engine`, `server.ollama_url`,
  `server.ollama_model`, `server.ollama_translate_model`.
- At start the server checks that Ollama runs and has the models, and prints a warning if
  not; dictionary lookups work either way. Translations then answer `engine_unavailable`
  with the reason (`Ollama has no model 'qwen3:8b'; run `ollama pull qwen3:8b` on the
  server`).
- Ollama decides about memory itself. If it runs out while loading a model, it may be
  stopped by the system; the request then says the connection to Ollama broke off, and
  Ollama's own log has the details. Choose a model that fits the machine's free memory.
- `model.idle_unload_secs` is passed to Ollama as `keep_alive`.
- Language rules and translation-only models do not apply with Ollama.
