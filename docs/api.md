# OfflineGloss HTTP API v1

`offlinegloss serve` offers dictionary lookup, translation, word explanations and a check of
English texts to other programs on this machine or your home network: the OfflineGloss CLI on another computer,
apps, scripts. This page describes every endpoint with examples. The examples are run by
the test suite against a real server (`crates/server/tests/api_doc.rs`), so they show what
the server actually answers. Model names, dictionary contents, timings and versions in your
answers will differ.

The authoritative contract is
[specs/003-home-server/contracts/http-api.md](../specs/003-home-server/contracts/http-api.md),
for the writing check
[specs/008-writing-assistant/contracts/http-api.md](../specs/008-writing-assistant/contracts/http-api.md).
For AI agents (Claude, GitHub Copilot, other MCP hosts), use the MCP tools instead of this API
(`offlinegloss mcp`).

## Getting started

```sh
offlinegloss serve                       # http://127.0.0.1:7737, this machine only
offlinegloss serve --listen 0.0.0.0:7737 # also reachable from the home network
export TOKEN=$(offlinegloss server token)
curl -s -H "Authorization: Bearer $TOKEN" http://127.0.0.1:7737/v1/info
```

The examples below use `http://127.0.0.1:7737` and `$TOKEN`. From another device, use
the server's network address instead.

## Rules for every request

- **Token.** Every path except `GET /v1/health` needs `Authorization: Bearer <token>`. The
  token is in `<data dir>/server/token` on the server; `offlinegloss server token` prints it
  and `offlinegloss server token --new` replaces it (restart the server afterwards). Without a
  valid token the answer is `401 unauthorized`, whatever the request contains.
- **No web pages.** Requests with an `Origin` header (that is, from a web page in a browser) get
  `403 forbidden`. The server sends no CORS headers. With `serve --no-auth`, which is allowed
  only on 127.0.0.1 or [::1], every request whose `Host` is not `127.0.0.1`, `localhost` or
  `[::1]` also gets `403 forbidden`.
- **JSON.** Bodies are JSON in UTF-8. POST requests must send
  `Content-Type: application/json`, otherwise the answer is `400 invalid_input`.
- **Limits.** A request body may be at most 1 MiB (`413 payload_too_large`). Text limits:
  `text` up to 10,000 characters (100,000 for a writing check without the model and for `/v1/text/…`,
  30,000 for a check with the model), `word` up to 100, `context` up to 1,000, `q` up to 200.
- **One generation at a time.** The server runs one translation, explanation or writing check
  with the model at a time.
  Other generation requests wait up to `server.queue_wait_secs` (default 10 seconds), then get
  `503 busy` with `Retry-After: 5`. Dictionary requests, `/v1/text/…` and the rules of the
  writing check never wait. The model part of a writing check asks the model request by request and
  lets other requests in between; a request waiting behind one of its requests does not get
  `busy`.
- **Cancelling.** Closing the connection stops the generation within a second.
- **Privacy.** The server keeps and logs no request text. Its log has one line per request
  with the time, operation, status, duration and model.

## `GET /v1/health`

Is the server up? This is the only path that needs no token.

<!-- example: health -->
```sh
curl -s http://127.0.0.1:7737/v1/health
```

```json
{ "status": "ok", "server_version": "0.1.0", "api_version": 1 }
```

## `GET /v1/info`

The engine, the models with their roles, the languages, the dictionaries and the operations
of this server. A role is `translate`, `explain`, or `lang:<code>` for a model that a
language rule picks (`model.by_language`). `operations` lists what the server can do beyond
`health` and `info`; newer servers may list more. `features` says what the writing check can
do beyond its first version: `write_long` (texts up to 30,000 characters with the model),
`write_only` (the `only` field), `write_sections` (the `sections` field), `write_paragraphs`
(the `paragraphs` and `format` fields) and `write_languages` (the paragraphs of Russian and Chinese
texts). `text` stands for the three paths under `/v1/text`. Older servers leave out what they do not
have.

<!-- example: info -->
```sh
curl -s -H "Authorization: Bearer $TOKEN" http://127.0.0.1:7737/v1/info
```

```json
{
  "server_version": "0.1.0",
  "api_version": 1,
  "engine": { "kind": "local" },
  "models": [
    { "id": "gemma-4-e2b-q4km", "name": "Gemma 4 E2B (4-bit)", "kind": "general",
      "roles": ["explain", "translate"] }
  ],
  "languages": ["zh", "en", "ru"],
  "dictionaries": [
    { "id": "cc-cedict", "name": "CC-CEDICT Chinese–English", "langs": ["zh", "en"],
      "license": "CC BY-SA 4.0", "entries": 125552 }
  ],
  "operations": ["lookup", "suggest", "translate", "explain", "write_check", "write_wordings",
                 "write_sections", "phrase", "text_structure", "text_repair", "text_breaks"],
  "features": ["write_long", "write_only", "write_sections", "write_paragraphs", "write_languages",
               "text"]
}
```

## `GET /v1/dict/lookup`

Looks a word up in the server's enabled dictionaries, as `offlinegloss lookup --json` does.

| Parameter | Meaning |
|---|---|
| `q` | the word or short phrase, 1–200 characters (required) |
| `lang` | `zh`, `en` or `ru`: treat `q` as this language and search only its dictionaries |
| `limit` | at most this many entries, 1–50, default 10 |

The answer lists the hits, grouped by dictionary in the server's dictionary order. `matched`
says how the entry was found: `exact`, `normalized`, `variant`, `form` (an inflected form,
with `form` and `tags`), `pinyin` or `prefix`. When nothing matches, `hits` is empty and
`suggestions` lists similar headwords.

<!-- example: lookup -->
```sh
curl -s -G -H "Authorization: Bearer $TOKEN" \
  --data-urlencode q=книгами http://127.0.0.1:7737/v1/dict/lookup
```

```json
{
  "query": "книгами",
  "detected_lang": "ru",
  "hits": [
    {
      "dict_id": "wikt-en-ru",
      "dict_name": "Russian–English (Wiktionary)",
      "matched": { "kind": "form", "form": "книгами", "tags": "instrumental plural" },
      "entry": {
        "headword": "книга",
        "pron": "кни́га",
        "pos": "noun",
        "variants": [],
        "body": {
          "format": "structured",
          "senses": [
            {
              "gloss": "book",
              "tags": [],
              "examples": [{ "text": "Я читаю книгу.", "translation": "I am reading a book." }]
            }
          ],
          "notes": null
        }
      }
    }
  ],
  "suggestions": []
}
```

## `GET /v1/dict/suggest`

Headwords that start with a prefix, for type-ahead. Same parameters as lookup.

<!-- example: suggest -->
```sh
curl -s -G -H "Authorization: Bearer $TOKEN" \
  --data-urlencode q=кни http://127.0.0.1:7737/v1/dict/suggest
```

```json
{ "prefix": "кни", "suggestions": ["книга"] }
```

## `POST /v1/translate`

Translates text with the server's model.

| Field | Meaning |
|---|---|
| `text` | the text, 1–10,000 characters (required) |
| `to` | target language `zh`, `en` or `ru`; default the server's `translate.target` |
| `from` | source language; detected when left out |
| `model` | a model installed on the server, like `--model`; otherwise the server chooses by its model roles and language rules |
| `stream` | `true` for an event stream (see below) |

The answer is the same as `offlinegloss translate --json`: the translation, the languages,
whether the source language was detected, the model and why it was chosen (`model_reason`:
`active`, `translate`, `explicit`, `lang:<code>`, …), `notes` when the server had to fall back
to another model, the number of parts a long text was split into, and the time in
milliseconds.

<!-- example: translate -->
```sh
curl -s -H "Authorization: Bearer $TOKEN" -H "Content-Type: application/json" \
  -d '{"text": "Я читаю книгу.", "to": "zh"}' http://127.0.0.1:7737/v1/translate
```

```json
{
  "text": "我在读书。", "from": "ru", "to": "zh", "detected": true,
  "model": "qwen3.5-4b-q4km", "model_reason": "active", "notes": [], "parts": 1, "ms": 1840
}
```

### Streaming

With `"stream": true` (or the header `Accept: text/event-stream`) the answer is a stream of
[Server-Sent Events](https://html.spec.whatwg.org/multipage/server-sent-events.html):

| Event | Data | When |
|---|---|---|
| `meta` | `{"model", "model_reason", "notes", "detected_from"}` | once, when the model is chosen |
| `status` | `{"state": "loading", "model", "progress"}`, then `{"state": "loaded", "model"}` | only when the model must be loaded first |
| `delta` | `{"text"}` | each new piece of the translation |
| `done` | the full answer, as without streaming | last event on success |
| `error` | `{"code", "message"}` | last event on failure |

Lines starting with `:` are keep-alive comments; ignore them, and ignore events you do not
know.

<!-- example: translate-stream -->
```sh
curl -s -N -H "Authorization: Bearer $TOKEN" -H "Content-Type: application/json" \
  -d '{"text": "Я читаю книгу.", "to": "zh", "stream": true}' \
  http://127.0.0.1:7737/v1/translate
```

```text
event: meta
data: {"model":"qwen3.5-4b-q4km","model_reason":"active","notes":[],"detected_from":"ru"}

event: status
data: {"state":"loading","model":"qwen3.5-4b-q4km","progress":0.0}

event: status
data: {"state":"loaded","model":"qwen3.5-4b-q4km"}

event: delta
data: {"text":"我在"}

event: delta
data: {"text":"读书。"}

event: done
data: {"text":"我在读书。","from":"ru","to":"zh","detected":true,"model":"qwen3.5-4b-q4km","model_reason":"active","notes":[],"parts":1,"ms":1840}
```

The same with the `Accept` header:

<!-- example: translate-accept -->
```sh
curl -s -N -H "Authorization: Bearer $TOKEN" -H "Content-Type: application/json" \
  -H "Accept: text/event-stream" \
  -d '{"text": "Я читаю книгу.", "to": "zh", "from": "ru"}' \
  http://127.0.0.1:7737/v1/translate
```

```text
event: meta
data: {"model":"qwen3.5-4b-q4km","model_reason":"active","notes":[],"detected_from":null}

event: status
data: {"state":"loading","model":"qwen3.5-4b-q4km","progress":0.0}

event: status
data: {"state":"loaded","model":"qwen3.5-4b-q4km"}

event: delta
data: {"text":"我在"}

event: delta
data: {"text":"读书。"}

event: done
data: {"text":"我在读书。","from":"ru","to":"zh","detected":false,"model":"qwen3.5-4b-q4km","model_reason":"active","notes":[],"parts":1,"ms":1840}
```

## `POST /v1/explain`

Explains a word in its context, based on the server's dictionaries.

| Field | Meaning |
|---|---|
| `word` | the word, 1–100 characters (required) |
| `context` | the sentence it appears in, up to 1,000 characters |
| `lang` | language of the explanation; default the server's `explain.lang` |
| `from` | language of the word; detected when left out |
| `model` | a general model installed on the server |
| `stream` | `true` for an event stream |

The answer is the same as `offlinegloss explain --json`: the dictionary entries the
explanation is based on (`dictionary`, `backed_by_dictionary`), and the explanation. The
explanation is either structured, as below (`"structured": true`), or
`{"text": "…", "structured": false}` when the model's output could not be read as structured.

<!-- example: explain -->
```sh
curl -s -H "Authorization: Bearer $TOKEN" -H "Content-Type: application/json" \
  -d '{"word": "книгами", "context": "Он пришёл домой с книгами.", "lang": "en"}' \
  http://127.0.0.1:7737/v1/explain
```

```json
{
  "word": "книгами",
  "context": "Он пришёл домой с книгами.",
  "lang": "en",
  "from": "ru",
  "model": "gemma-4-e2b-q4km",
  "model_reason": "active",
  "notes": [],
  "dictionary": [
    {
      "dict_id": "wikt-en-ru",
      "dict_name": "Russian–English (Wiktionary)",
      "matched": { "kind": "form", "form": "книгами", "tags": "instrumental plural" },
      "entry": { "headword": "книга", "…": "…" }
    }
  ],
  "backed_by_dictionary": true,
  "explanation": {
    "lemma": "книга",
    "pos": "noun",
    "pronunciation": "кни́гами",
    "meaning_in_context": "books (instrumental: 'with books')",
    "senses": ["book"],
    "examples": [{ "source": "Я читаю книгу.", "translation": "I am reading a book." }],
    "notes": "Instrumental plural of книга.",
    "structured": true
  }
}
```

A streamed explanation sends `dictionary` (the entries, before any model is chosen), `meta`,
`status` while the model loads, then `done`. Explanations are not streamed word by word.

<!-- example: explain-stream -->
```sh
curl -s -N -H "Authorization: Bearer $TOKEN" -H "Content-Type: application/json" \
  -d '{"word": "книгами", "lang": "en", "stream": true}' \
  http://127.0.0.1:7737/v1/explain
```

```text
event: dictionary
data: {"entries":[{"dict_id":"wikt-en-ru","dict_name":"Russian–English (Wiktionary)","matched":{"kind":"form","form":"книгами","tags":"instrumental plural"},"entry":{"headword":"книга","…":"…"}}]}

event: meta
data: {"model":"gemma-4-e2b-q4km","model_reason":"active","notes":[],"detected_from":"ru"}

event: status
data: {"state":"loading","model":"gemma-4-e2b-q4km","progress":0.0}

event: status
data: {"state":"loaded","model":"gemma-4-e2b-q4km"}

event: done
data: {"word":"книгами","context":null,"lang":"en","from":"ru","model":"gemma-4-e2b-q4km","model_reason":"active","notes":[],"dictionary":[{"…":"…"}],"backed_by_dictionary":true,"explanation":{"lemma":"книга","…":"…"}}
```

## `POST /v1/write/check`

Says what could be better in an English text, with a reason for each finding. Nothing is
rewritten: your app shows the findings and the writer decides. In Russian and Chinese texts it finds
too long paragraphs, without the model.

| Field | Meaning |
|---|---|
| `text` | the text, 1–100,000 characters; 1–30,000 with the model part, or 30,000 in the chosen `sections` or `paragraphs` (required) |
| `parts` | `["rules"]` (default): instant, no model; `["rules", "model"]`: also missing parts, the main message, tone, grammar and repeated sections of a report; `["model"]`: only those |
| `intent` | `email`, `request`, `introduction`, `announcement`, `apology`, `reply`, `out_of_office` or `report`; the model proposes one when left out |
| `audience` | who reads it: `co_worker`, `manager`, `external` or `general`; default the server's `write.audience` |
| `profile` | limits of an `email` or a `document`; default from the intent, the server's `write.profile` or the text |
| `indirect` | `true`: the main message comes late on purpose |
| `model` | a general model installed on the server |
| `only` | run only these categories, for example `["spelling", "grammar"]`; the server's `write.off` is not used then. `long_paragraph` names one rule of the category `long_sentence` |
| `sections` | check only these sections, by number or heading, as [`/v1/write/sections`](#post-v1writesections) lists them, for example `[3, "Cloud costs"]`; places stay in the whole text |
| `paragraphs` | check only these paragraphs, by number or range, as [`/v1/text/structure`](#post-v1textstructure) lists them, for example `[7, "3-5"]`; not together with `sections` |
| `format` | how the text is written: `plain`, `markdown` (default) or `org` |
| `stream` | `true` for an event stream |

The server's `write.*` settings decide the limits and which categories are off.

A text over 10,000 characters is read part by part: the model sees the start and the end for
the missing parts and the main message, each part of up to 2,000 characters for its tone, the
most alike sections in pairs for repetition, and every sentence for grammar. That takes minutes
(about 25 for 30,000 characters on a laptop); `only` and `sections` make it shorter. Requests of
other clients are let in between the requests of a long check.

<!-- example: write-check -->
```sh
curl -s -H "Authorization: Bearer $TOKEN" -H "Content-Type: application/json" \
  -d '{"text": "We utilize it."}' http://127.0.0.1:7737/v1/write/check
```

```json
{
  "profile": "document",
  "intent": null,
  "intent_proposed": false,
  "audience": "general",
  "summary": { "sentences": 1, "words": 3, "grade": 5.2, "reading_secs": 1,
               "by_category": { "simpler_word": 1, "…": "…" }, "off": [], "skipped": [] },
  "findings": [
    { "id": "r1", "category": "simpler_word", "rule": "simpler_word", "origin": "rule",
      "priority": "normal", "places": [{ "start": 3, "end": 10, "quote": "utilize" }],
      "reason": "A shorter word reads faster.", "suggestions": ["use"] }
  ],
  "main_message": null,
  "tone": null,
  "model": null
}
```

- `places` are counted in characters (Unicode code points) from 0, `end` exclusive, in the
  text as you sent it. JavaScript, Java and others count UTF-16 units, so use `quote` to find
  the place there when the text has emoji. An empty list means the whole text.
- `origin` is `rule` or `model`, `priority` is `high`, `normal` or `low`. Show a `category` you
  do not know by its name.
- `suggestions`: replacements for the place, or phrases to add when there is no place.
- `skipped` lists checks that did not run and why, for example spelling without an
  English–English dictionary.
- `not_run` lists checks that were chosen but did not run, with a `reason`: `needs_ai` (a
  model check in `only` without the model part), `whole_text` (missing parts and the main
  message when `sections` or `paragraphs` are chosen), `not_report` (repeated sections of a text
  that is not a report), `unreadable` (the model's answer could not be read), `language` (the check
  reads English texts only).
- For a long text or chosen sections, `sections` lists the sections read (`number`, `heading`,
  `start`, `end`), `not_read` the parts the model could not read (`number`, `heading`, `check`,
  `reason`), and a tone or grammar finding has the `section` it is in. Where a text is read by
  paragraph, `not_read` has the `paragraph` instead.
- In a text of more than one paragraph a finding has the `paragraph` it is in, and the `heading`
  above, if there is one.
- `summary` may have `lang` (the text is Russian or Chinese; only its paragraphs were checked, and
  `grade` is 0), `assumed_paragraphs` (the text has no paragraphs; it was read in so many) and
  `looks_raw` (it looks like raw OCR text; see [`/v1/text/repair`](#post-v1textrepair)).
- `main_message` may have `"uncertain": true`: a long text without headings.
- A paragraph is too long with more than 5 sentences in an email, or more than 200 words (350
  characters in Chinese) in another text, unless the server's settings say otherwise. The finding has
  the category `long_sentence` and the rule `long_paragraph`. Its `breaks`, at most three with the best
  first, say where a new paragraph could start; your app puts the blank line in when the writer
  accepts one.

<!-- example: write-check-paragraph -->
```sh
curl -s -H "Authorization: Bearer $TOKEN" -H "Content-Type: application/json" \
  -d '{"text": "Прочитайте это.\n\nСклад открылся в июле. Все товары лежат на складе. На складе есть надписи. Водители выбирают смену. Первая смена начинается в шесть. Водители любят раннюю смену.", "profile": "email", "only": ["long_paragraph", "spelling"]}' \
  http://127.0.0.1:7737/v1/write/check
```

```json
{
  "profile": "email",
  "intent": null,
  "intent_proposed": false,
  "audience": "general",
  "summary": { "lang": "ru", "sentences": 7, "words": 27, "grade": 0.0, "reading_secs": 9,
               "by_category": { "long_sentence": 1 }, "off": ["long_sentence", "…"], "skipped": [],
               "not_run": [{ "check": "spelling", "reason": "language" }] },
  "findings": [
    { "id": "r1", "category": "long_sentence", "rule": "long_paragraph", "origin": "rule",
      "priority": "normal",
      "places": [{ "start": 17, "end": 178, "quote": "Склад открылся в июле. …" }],
      "reason": "This paragraph has 6 sentences. Shorter ones, up to 5, are easier to scan.",
      "suggestions": [],
      "breaks": [{ "at": 92, "quote": "Водители выбирают смену.",
                   "reason": "The text turns from “складе” to “Водители, смену”." }],
      "paragraph": 2 }
  ],
  "main_message": null,
  "tone": null,
  "model": null
}
```

<!-- example: write-check-only -->
```sh
curl -s -H "Authorization: Bearer $TOKEN" -H "Content-Type: application/json" \
  -d '{"text": "# Costs\n\nWe utilize it.\n\n# Plans\n\nIn order to grow, we hire.", "only": ["simpler_word", "grammar"], "sections": ["Costs"]}' \
  http://127.0.0.1:7737/v1/write/check
```

```json
{
  "profile": "document",
  "intent": null,
  "intent_proposed": false,
  "audience": "general",
  "summary": { "sentences": 4, "words": 11, "grade": 0.5, "reading_secs": 4,
               "by_category": { "simpler_word": 1 }, "off": ["long_sentence", "…"], "skipped": [],
               "not_run": [{ "check": "grammar", "reason": "needs_ai" }], "…": "…" },
  "findings": [
    { "id": "r1", "category": "simpler_word", "rule": "simpler_word", "origin": "rule",
      "priority": "normal", "places": [{ "start": 12, "end": 19, "quote": "utilize" }],
      "heading": "Costs", "paragraph": 1,
      "reason": "A shorter word reads faster.", "suggestions": ["use"] }
  ],
  "main_message": null,
  "tone": null,
  "model": null
}
```

With the model part, `model` says which model ran. If that part fails, the answer is still
200 with the rule findings, and `model.error` has the `code` and `message`. Only when you ask for
`["model"]` alone is it an error response.

A streamed check sends the rule findings at once, then each result of the model:

| Event | Data | When |
|---|---|---|
| `findings` | `{"check": "rules", "findings", "summary"}` | first, before waiting for the model |
| `meta`, `status` | as for translations | the model is chosen and loaded |
| `findings` | `{"check", "findings", …}` with only the new findings | after each request to the model: `intent` (with `intent`, `intent_proposed`), `parts` (with `main_message`), `tone` (with `tone`), `overlap` (repeated sections, only for a `report` with several headings), `grammar` (every five sentences) |
| `plan` | `{"requests", "parts", "checks", "estimate_secs"}` | a long text or chosen sections: once, before the first request after `intent` |
| `progress` | `{"done", "requests", "check", "section", "paragraph", "remaining_secs"}` | a long text, chosen sections or paragraphs: after each request; `section` when the request was about one, `paragraph` where the text is read by paragraph |
| `done` | the full answer, as without streaming | last event |

<!-- example: write-check-stream -->
```sh
curl -s -N -H "Authorization: Bearer $TOKEN" -H "Content-Type: application/json" \
  -d '{"text": "Hi Anna,\n\nWe utilize the new contract. Could you please check it? She have waited for long.\n\nBest regards,\nTom", "parts": ["model"], "stream": true}' \
  http://127.0.0.1:7737/v1/write/check
```

```text
event: meta
data: {"model":"gemma-4-e2b-q4km","model_reason":"active","notes":[],"detected_from":null}

event: status
data: {"state":"loading","model":"gemma-4-e2b-q4km","progress":0.0}

event: status
data: {"state":"loaded","model":"gemma-4-e2b-q4km"}

event: findings
data: {"check":"intent","findings":[],"intent":"request","intent_proposed":true}

event: findings
data: {"check":"parts","findings":[{"id":"m1","category":"missing_part","rule":"by_when","origin":"model","priority":"high","places":[],"reason":"The text does not say by when you need it.","suggestions":["by [day, time, time zone]"]}],"main_message":{"quote":"Could you please check it?","start":39,"end":65,"early":true}}

event: findings
data: {"check":"tone","findings":[],"tone":{"fits":true,"reason":"Polite and short."}}

event: findings
data: {"check":"grammar","findings":[{"id":"m3","category":"grammar","rule":"sentence","origin":"model","priority":"high","places":[{"start":66,"end":91,"quote":"She have waited for long."}],"reason":"\"have\" should be \"has\".","suggestions":["She has waited for long."]}]}

event: done
data: {"profile":"document","intent":"request","intent_proposed":true,"audience":"general","summary":{"…":"…"},"findings":[{"…":"…"}],"main_message":{"…":"…"},"tone":{"fits":true,"reason":"Polite and short."},"model":{"id":"gemma-4-e2b-q4km","reason":"active","notes":[],"ms":21400,"error":null}}
```

## `POST /v1/write/sections`

The sections of a text, for the `sections` field of a check: instant, without the model.
Section 0 is the text before the first heading, when there is one. `start` and `end` count
characters as in `places`. `format` is optional, as in a check.

<!-- example: write-sections -->
```sh
curl -s -H "Authorization: Bearer $TOKEN" -H "Content-Type: application/json" \
  -d '{"text": "Intro words.\n\n# Costs\n\nWe utilize it.\n\n# Plans\n\nWe hire."}' \
  http://127.0.0.1:7737/v1/write/sections
```

```json
{
  "chars": 56,
  "sections": [
    { "number": 0, "heading": "", "start": 0, "end": 14, "chars": 14 },
    { "number": 1, "heading": "Costs", "start": 14, "end": 39, "chars": 25 },
    { "number": 2, "heading": "Plans", "start": 39, "end": 56, "chars": 17 }
  ]
}
```

## `POST /v1/write/wordings`

Up to three other wordings for one place of a text, from the server's model.

| Field | Meaning |
|---|---|
| `text` | the whole text, 1–10,000 characters (required) |
| `start`, `end` | the place, in characters as above; at most 1,000 characters in one paragraph (required) |
| `problem` | what is wrong there, up to 300 characters, for example the `reason` of a finding |
| `needs_fact` | `true`: a fact is missing that only the writer knows; only wordings with a placeholder such as `[date]` are returned. Use it for `vague` findings |
| `format` | how the text is written, as in a check |
| `audience`, `model`, `stream` | as above; the events are `meta`, `status` and `done` |

<!-- example: write-wordings -->
```sh
curl -s -H "Authorization: Bearer $TOKEN" -H "Content-Type: application/json" \
  -d '{"text": "Hi Anna,\n\nWe utilize the new contract. Could you please check it? She have waited for long.\n\nBest regards,\nTom", "start": 13, "end": 20, "problem": "A shorter word reads faster."}' \
  http://127.0.0.1:7737/v1/write/wordings
```

```json
{
  "place": { "start": 10, "end": 38, "quote": "We utilize the new contract." },
  "suggestions": ["We use the new contract."],
  "model": "gemma-4-e2b-q4km", "model_reason": "active", "notes": [], "ms": 6200
}
```

A suggestion replaces the whole `place` of the answer, which is your place widened to whole
sentences. `suggestions` is empty when the model has no better wording.

## `POST /v1/text/structure`

The paragraphs of an English, Russian or Chinese text, with or without headings: instant, without the
model. Paragraph numbers are the same in every request for the same text; use them in `paragraphs`.

| Field | Meaning |
|---|---|
| `text` | the text, 1–100,000 characters (required) |
| `format` | `plain`, `markdown` (default) or `org`. Name it for Org files: `*` means a heading there and a list item in Markdown |

<!-- example: text-structure -->
```sh
curl -s -H "Authorization: Bearer $TOKEN" -H "Content-Type: application/json" \
  -d '{"text": "* Costs\n\nWe paid more. It hurt.\n\n- one\n- two\n", "format": "org"}' \
  http://127.0.0.1:7737/v1/text/structure
```

```json
{
  "chars": 45,
  "lang": "en",
  "looks_raw": false,
  "headings": [{ "text": "Costs", "start": 2, "end": 7 }],
  "paragraphs": [
    { "number": 1, "kind": "paragraph", "start": 9, "end": 31, "chars": 22, "sentences": 2,
      "first_words": "We paid more. It hurt.", "heading": "Costs", "lang": "en", "assumed": false },
    { "number": 2, "kind": "list", "start": 35, "end": 44, "chars": 9, "sentences": 2,
      "first_words": "one", "heading": "Costs", "lang": "en", "assumed": false }
  ]
}
```

- `kind` is `paragraph`, `list` (one number for the whole list; `sentences` counts its items) or
  `quotation`.
- `assumed`: the text has no blank lines there, and the border was found by its words.
- `lang` of a paragraph is null when its language is not supported.
- `looks_raw`: it looks like raw OCR text.

## `POST /v1/text/repair`

Puts the lines and split words of raw text, such as OCR output, together, and takes out page numbers
and lines without words. No word is changed. The answer has the new text and every change with its
reason; show the doubtful ones (`"certain": false`) to the user before you use the text. The server
uses its dictionaries to tell a split word from a hyphen; without them more changes are doubtful.

| Field | Meaning |
|---|---|
| `text` | the raw text with its line breaks, 1–100,000 characters (required) |
| `format` | as above |
| `refuse` | changes to leave out: ids of an earlier answer for the same text, or kinds, for example `["c12", "move_caption"]` |

<!-- example: text-repair -->
```sh
curl -s -H "Authorization: Bearer $TOKEN" -H "Content-Type: application/json" \
  -d '{"text": "Мастер пришёл рано утром и сразу начал рабо-\nту в подвале старого дома, где было холодно\nи темно, но света хватало для всех.\n\n42\n\nПотом он закрыл дверь и ушёл домой.\n"}' \
  http://127.0.0.1:7737/v1/text/repair
```

```json
{
  "text": "Мастер пришёл рано утром и сразу начал работу в подвале старого дома, где было холодно и темно, но света хватало для всех.\n\nПотом он закрыл дверь и ушёл домой.\n",
  "lang": "ru",
  "nothing_to_do": false,
  "counts": { "join_lines": 1, "join_word": 1, "page_number": 1 },
  "changes": [
    { "id": "c1", "kind": "join_word", "certain": true, "line": 1, "before": "рабо- / ту",
      "after": "работу", "reason": "The word was split at the end of a line." },
    { "id": "c2", "kind": "join_lines", "certain": true, "line": 2, "before": "холодно / и",
      "after": "холодно и", "reason": "The sentence goes on in the next line." },
    { "id": "c3", "kind": "page_number", "certain": true, "line": 5, "before": "42", "after": "",
      "reason": "A number alone on its line." }
  ],
  "doubtful_lines": []
}
```

- `kind` is `join_lines`, `join_word`, `keep_hyphen` (joined, and the hyphen belongs to the word),
  `page_number`, `noise` or `move_caption`. `line` counts from 1 in the text you sent.
- `doubtful_lines` stay in the text as they are (`line`, `text`, `kind`, `reason`). `kind` is `noise` (it
  may be noise) or `columns` (two columns side by side, which are not taken apart).
- `nothing_to_do`: the text needs no repair and comes back unchanged.

## `POST /v1/text/breaks`

Places where new paragraphs could start: in a text without blank lines, and in paragraphs that are too
long. They are proposals for the writer. The text is not changed: your app puts a blank line at `at`,
in place of the white space there, when the writer accepts one.

| Field | Meaning |
|---|---|
| `text` | the text, 1–100,000 characters (required) |
| `format` | as above |
| `paragraphs` | only the places in these paragraphs, by number or range, for example `[2, "4-6"]` |

The limits are those of a check: of an email when the text starts with a line `Subject: …`, else of a
document.

<!-- example: text-breaks -->
```sh
curl -s -H "Authorization: Bearer $TOKEN" -H "Content-Type: application/json" \
  -d '{"text": "Subject: News\n\nThe warehouse opened in July. All goods lie in the warehouse. The warehouse has labels. Drivers choose a shift. The first shift starts at six. Drivers like the early shift."}' \
  http://127.0.0.1:7737/v1/text/breaks
```

```json
{
  "lang": "en",
  "breaks": [
    { "id": "b1", "paragraph": 1, "at": 103, "quote": "Drivers choose a shift.",
      "before": ["warehouse"], "after": ["shift", "Drivers"],
      "reason": "The text turns from “warehouse” to “shift, Drivers”." }
  ]
}
```

## `POST /v1/phrase`

Other ways to say an English word or idea: synonyms from the server's thesaurus, phrases from the
built-in phrase bank, and, from the server's model, phrasings, idioms, phrasal verbs and sayings.
They are offers for the writer to choose from.

| Field | Meaning |
|---|---|
| `query` | a word, an expression, a phrase bank function or an idea in a few words, 1–200 characters (required) |
| `sentence` | the sentence `query` stands in, up to 500 characters; `query` must be in it. The model then gives replacements that change nothing else in the sentence |
| `kinds` | only these: `synonym`, `bank`, `phrasing`, `idiom`, `phrasal_verb`, `saying`; default all |
| `register` | only `formal`, `neutral` or `informal` results |
| `parts` | `["offline"]` (default): instant, no model, never waits for another request; `["offline", "model"]`: also the model's results; `["model"]`: only those |
| `all` | `true`: every sense, and dated and offensive synonyms |
| `model`, `stream` | as above |

<!-- example: phrase -->
```sh
curl -s -H "Authorization: Bearer $TOKEN" -H "Content-Type: application/json" \
  -d '{"query": "issue"}' http://127.0.0.1:7737/v1/phrase
```

```json
{
  "query": "issue",
  "base_form": null,
  "groups": [
    { "kind": "synonym", "pos": "noun",
      "meaning": "An important question that is in dispute and must be settled.",
      "example": "The issue of the budget came up again.", "function": null,
      "results": [
        { "text": "matter", "meaning": null, "register": "unknown", "labels": [],
          "example": null, "source": "thesaurus", "confirmed": null, "level": null,
          "sentence": null }
      ] }
  ],
  "hidden": 0,
  "skipped": [],
  "model": null
}
```

- Groups come in the order `synonym`, `bank`, `phrasing`, `idiom`, `phrasal_verb`, `saying`.
  A `synonym` group is one sense, with its part of speech, meaning and example; a `bank` group
  is one function of the phrase bank (`function`: `{"id", "name"}`, its description in
  `meaning`). Phrases for requests have a `level` of politeness, from 1 (direct) to 4 (most
  polite).
- `register` of a result is `formal`, `neutral`, `informal` or `unknown`; `labels` are the
  thesaurus's own labels, such as `dated`.
- `source` is `thesaurus`, `phrase_bank` or `model`. A model result has `confirmed`: `true` when
  an installed dictionary lists it, `false` when none does. When the dictionary lists it with more
  meanings than the one given, `also` names up to two of them (`"also": ["to subtract
  something"]`); otherwise the field is absent.
- `base_form`: the word that was searched when `query` is an inflected form, such as `improve`
  for `improved`.
- `hidden`: results left out (other senses, dated and offensive words); `all` shows them.
- `skipped` lists what did not run and why, for example `synonyms` without a thesaurus,
  or with one that is switched off.

With a sentence and the model part:

<!-- example: phrase-in-sentence -->
```sh
curl -s -H "Authorization: Bearer $TOKEN" -H "Content-Type: application/json" \
  -d '{"query": "issue", "sentence": "We discussed the issue.", "kinds": ["phrasing"], "parts": ["offline", "model"]}' \
  http://127.0.0.1:7737/v1/phrase
```

```json
{
  "query": "issue",
  "base_form": null,
  "groups": [
    { "kind": "phrasing", "pos": null, "meaning": null, "example": null, "function": null,
      "results": [
        { "text": "matter", "meaning": null, "register": "neutral", "labels": [],
          "example": null, "source": "model", "confirmed": null, "level": null,
          "sentence": "We discussed the matter." }
      ] }
  ],
  "hidden": 0,
  "skipped": [],
  "model": { "id": "gemma-4-e2b-q4km", "reason": "active", "notes": [], "ms": 4100,
             "error": null }
}
```

A replacement is left out when the model changed anything else in the sentence. When the model
part fails and `offline` was asked for too, the answer is still `200` with the offline results
and `model.error` (`{"code", "message"}`); with `["model"]` alone it is the error.

A stream sends the offline results first, as `phrases` (`{"base_form", "groups", "hidden",
"skipped"}`), then `meta` and `status` while the model works, then `done`:

<!-- example: phrase-stream -->
```sh
curl -s -N -H "Authorization: Bearer $TOKEN" -H "Content-Type: application/json" \
  -d '{"query": "issue", "sentence": "We discussed the issue.", "parts": ["offline", "model"], "stream": true}' \
  http://127.0.0.1:7737/v1/phrase
```

```text
event: phrases
data: {"base_form":null,"groups":[{"kind":"synonym","pos":"noun","…":"…"}],"hidden":0,"skipped":[]}

event: meta
data: {"model":"gemma-4-e2b-q4km","model_reason":"active","notes":[],"detected_from":null}

event: status
data: {"state":"loading","model":"gemma-4-e2b-q4km","progress":0.0}

event: status
data: {"state":"loaded","model":"gemma-4-e2b-q4km"}

event: done
data: {"query":"issue","base_form":null,"groups":[{"kind":"synonym","…":"…"},{"kind":"phrasing","…":"…"}],"hidden":0,"skipped":[],"model":{"id":"gemma-4-e2b-q4km","…":"…"}}
```

## `GET /v1/phrase/functions`

The functions of the phrase bank, for a `query` such as `request`: instant, without the model.

<!-- example: phrase-functions -->
```sh
curl -s -H "Authorization: Bearer $TOKEN" http://127.0.0.1:7737/v1/phrase/functions
```

```json
{
  "functions": [
    { "id": "request", "name": "Polite request",
      "description": "asking someone to do something, from direct to most polite",
      "phrases": 11 }
  ]
}
```

## Errors

Every error has the same body, and in a stream the last event is `error` with the inner
object:

```json
{ "error": { "code": "busy", "message": "the model is busy with another request; try again in 5 seconds", "retry_after": 5 } }
```

The `code` is stable; the `message` is for people and may change. `busy` errors also carry
`retry_after` in seconds, the same as the `Retry-After` header.

| Code | HTTP | Meaning |
|---|---|---|
| `invalid_input` | 400 | bad or unsupported language, text too long, empty word, bad JSON, POST without `Content-Type: application/json` |
| `unauthorized` | 401 | missing or wrong token |
| `forbidden` | 403 | a request from a web page (`Origin` header), or a non-local `Host` with `--no-auth` |
| `not_found` | 404 | unknown path, or a `model` the server does not have |
| `payload_too_large` | 413 | body over 1 MiB |
| `model_needed` | 503 | the server has no usable model (lookups still work) |
| `engine_unavailable` | 503 | the engine is not reachable (Ollama down, its model missing) or the server is shutting down |
| `memory` | 503 | the model does not fit in the server's available memory now |
| `busy` | 503 | another generation is running and the wait ran out; see `Retry-After` |
| `internal` | 500 | anything else |

Treat a code you do not know like `internal`.

<!-- example: error-unauthorized status=401 -->
```sh
curl -s -H "Authorization: Bearer wrong" http://127.0.0.1:7737/v1/info
```

```json
{ "error": { "code": "unauthorized", "message": "missing or wrong access token: send `Authorization: Bearer <token>`; `offlinegloss server token` on the server shows it" } }
```

<!-- example: error-invalid-input status=400 -->
```sh
curl -s -H "Authorization: Bearer $TOKEN" -H "Content-Type: application/json" \
  -d '{"text": "Я читаю книгу.", "to": "de"}' http://127.0.0.1:7737/v1/translate
```

```json
{ "error": { "code": "invalid_input", "message": "invalid JSON body: unknown variant `de`, expected one of `zh`, `en`, `ru` at line 1 column 37" } }
```

<!-- example: error-unknown-model status=404 -->
```sh
curl -s -H "Authorization: Bearer $TOKEN" -H "Content-Type: application/json" \
  -d '{"text": "Я читаю книгу.", "to": "zh", "model": "no-such-model"}' \
  http://127.0.0.1:7737/v1/translate
```

```json
{ "error": { "code": "not_found", "message": "not found: model 'no-such-model' is not installed (see `offlinegloss model list`)" } }
```

<!-- example: error-web-page status=403 -->
```sh
curl -s -H "Origin: http://example.com" http://127.0.0.1:7737/v1/health
```

```json
{ "error": { "code": "forbidden", "message": "requests from web pages are not accepted (the request has an Origin header)" } }
```

## Compatibility

Within v1 the API changes only by adding things:

- New operations appear in `info.operations` and as new paths.
- New request fields are optional; new response fields and new event names may appear.
  Ignore what you do not know.
- No field, error code or event is removed or renamed within v1.

A server that is older than your client answers `404 not_found` for an operation it does not
have; `GET /v1/health` tells you its version.
