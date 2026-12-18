# Contract: CLI — additions to `offlinegloss write`

Everything of [008's CLI](../../008-writing-assistant/contracts/cli.md) stays. JSON shapes are those
of [http-api.md](http-api.md). Exit codes as in 008.

## Shared options (new)

| Option | Commands | Meaning |
|---|---|---|
| `--only <C,…>` | `check`, `review` | run only these categories (names of 008, also with spaces or hyphens: `simpler word`). Replaces `write.off` for this run. Unknown name: exit 2 with the known names, nothing runs |
| `--section <N\|HEADING>` | `check`, `review` | check only this section; repeatable. Unknown or twice-matching heading: exit 2 and the section list on stderr, nothing runs |

Both work without `--ai`: the instant rules then run only for the chosen categories and sections.
Chosen model categories without `--ai` are named on one line: `not run: grammar, tone (they need
the AI check; add --ai)`. With `--ai` and more than 30,000 characters (whole text or chosen sections
together): rule part, then exit 2: `the text has 41250 characters; the AI check reads at most 30000.
Choose sections to check a longer text`. *(Wording as implemented, 2026-12-18.)*

## `write sections`

```
offlinegloss write sections [TEXT | --file <PATH>]
```

```
 #  HEADING                              CHARS
 0  (before the first heading)              212
 1  Response times                        1,480
 2  Billing system                          960
 …
14  Summary                                 340

15 sections · 24,033 characters · the AI check reads up to 30,000
```

Instant, no model (FR-016). `--json`: `{ "sections": [ { number, heading, start, end, chars } ],
"chars": 24033 }` as in `/v1/write/sections`.

## `write check --ai` on a long text

Before the model starts (stderr, FR-020):

```
── AI check (gemma-4-e2b-q4km) ──
Reading 24,033 characters in 89 requests (15 tone parts, frame, pairs, grammar). About 21 minutes. Ctrl-C stops and keeps what is found.
```

During the check, one line on stderr that is rewritten in a terminal (and printed every request when
not a terminal): `[34/89] grammar · section 7 “Cloud costs” · about 12 minutes left`. *(As
implemented: the plan event has no count per kind, so only tone parts are counted.)* Findings go to
stdout as they arrive, grouped as in 008 (intent, missing parts, main message, tone, repeated
sections, grammar), each with its place; tone and grammar findings also name their section.

The summary adds what did not run (FR-018):

```
not run: missing part, main message (they need the whole text, and sections were chosen)
not read: grammar in section 9 “Audit” (the model's answer could not be read)
```

Ctrl-C: stops at once (130), keeps what was printed, and prints `not read: 55 of 89 requests to the
model did not run; check the rest with --section` on stderr. *(As implemented: the requests left
are counted, not listed by section.)*

## `write review`

Takes `--only` and `--section` and checks with them. Wordings (`w`) work in texts of up to 30,000
characters; the model sees only the sentence, as in 008 (research R10, corrected).

## `write wordings`

Texts of up to 30,000 characters (was 10,000), with the context rule of R10.

## Remote (`--server`)

As in 008. Against a server without `info.features` `write_long` / `write_only` /
`write_sections`, a request that needs them prints the rule part and then: `the server is older
than this client; update it to check long texts, choose checks or sections` (exit 0; FR-025).
