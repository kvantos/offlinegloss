# Contract: CLI — `offlinegloss write`

Global options, exit codes and the JSON error shape are those of
[001](../../001-dictionary-lookup/contracts/cli.md),
[002](../../002-local-llm/contracts/cli.md) and [003](../../003-home-server/contracts/cli.md).
JSON shapes are those of the HTTP API ([http-api.md](http-api.md)). Nothing in this group writes to
the history (FR-031).

## Input (all commands that take a text)

`[TEXT]`, or `--file <PATH>`, or standard input when neither is given and stdin is not a terminal.
More than one, or none: exit 2. Empty text, text that is not valid UTF-8, or more than 100,000
characters: exit 2. Text that is not mostly English: exit 2, "only English texts can be checked".

## Shared options

| Option | Meaning |
|---|---|
| `--intent <I>` | `email`, `request`, `introduction`, `announcement`, `apology`, `reply`, `out-of-office`, `report` |
| `--audience <A>` | `co-worker`, `manager`, `external`, `general`; default `write.audience` |
| `--profile <P>` | `email` or `document`. Default: from the intent; else `write.profile`; else `email` when the text starts with `Subject:`, otherwise `document` |
| `--indirect` | a late main message is intended (bad news, cultures where directness is impolite) |
| `--ai` | also run the model part |
| `--show-hidden` | also show dismissed findings, marked `hidden` |

With `--ai`, the options of `explain` apply: `--model`, `--force-load`, `--threads`, `--server`,
`--token`, `--local`. Without `--ai`, they exit 2, naming `--ai`.

## `write check`

```
offlinegloss write check [TEXT | --file <PATH>] [shared options]
```

```
Subject: Budget figures

Hi Anna,

We will [utilize¹] the new tool [in order to²] make reports. The instructions [weren't
followed³].

 #  CATEGORY      TEXT              WHY
 1  simpler word  utilize           A shorter word reads faster. → use
 2  simpler word  in order to       These words say more than they need to. → to
 3  passive       weren't followed  Passive: the reader cannot always see who acts. Fine when you
                                    want to avoid blaming someone.
 –  structure     (whole text)      The email ends without a closing. → Best regards, / Kind
                                    regards,

4 findings · 2 sentences · 15 words · grade 5 · reads in 5 s · profile email
simpler word 2 · passive 1 · structure 1
```

- Highlights use one color per category and always the bracket and number, so they work without
  color (FR-002).
- With `--ai`, the rule part is printed first, then `── AI check (<model>) ──` with: the intent
  (`request (proposed; choose with --intent)` when not given), missing parts with key language,
  main message, tone, grammar, and for reports the report checks.
- The text and findings go to stdout; notes (spelling skipped, hidden count, loading) to stderr.
- Exit 0 with or without findings (FR-005). With `--ai` and a failed model part, the rule part is
  printed and the exit code is that of `explain` in the same situation: 6, 7, 130, or 2 for a
  refused token. An unreadable model answer is a note and exit 0.
- `--ai` with more than 10,000 characters: rule part, then exit 2 naming the limit.
- `--json`: one `CheckResult`; when the model part failed, its `model.error` is set.

## `write wordings`

```
offlinegloss write wordings [TEXT | --file <PATH>] --finding <N> [shared options]
offlinegloss write wordings [TEXT | --file <PATH>] --quote <WORDS> [--problem <WHY>]
```

Up to three other wordings for one place, one per line; placeholders look like `[day, time]`.
`--finding N` is the number from `write check` (rule findings; the same text and settings give the
same numbers); no such number: exit 1; a finding about the whole text: exit 2. `--quote` names any
place by its words, for example one that the AI check found; not in the text: exit 1. One of the two
is required. A wording replaces the whole sentence around the place, which is named on stderr
(`instead of: …`); only the wordings go to stdout. For a vague word found by the rules (`--finding`),
only wordings with a placeholder count. No usable wording: `no better wording found`, exit 0. Always
uses a model (`--ai` is not needed).

## `write review`

```
offlinegloss write review --file <PATH> [--out <PATH>] [shared options]
```

Needs a terminal (else exit 2). For each finding it shows the sentence and the reason, then asks:

```
[1-3] use suggestion  [e]dit  [w]ordings  [d]ismiss  [s]kip  [q]uit >
```

A finding with several places asks once per place. `e` asks for the new text of the highlighted place
(`-` removes it); `w` asks the model and then offers its answers
as numbers; `d` on an unknown word asks `this [t]ext or [a]ll texts`; with `--show-hidden`, `r`
restores a dismissed finding. Enter alone skips. At the end, or after `q` or Ctrl-C, the changes are
listed and it asks `Save 3 changes to <PATH>? [y/N]`. Default: no. If the file changed on disk since
it was read, it is not overwritten: it asks for another file, and without one exits 4. An existing `--out` file
is overwritten only after a question.

## `write words` and `write dismissed`

```
offlinegloss write words list | add <WORD>... | remove <WORD>...
offlinegloss write dismissed count | clear [--yes]
```

`words` is the list of own words never reported as unknown. `dismissed` can only count and clear:
the stored marks cannot be turned back into text.

## `eval --only write`

Runs the writing set instead of the translation set. Report, `.jsonl` and `.summary.json` as in 002
and 007; `eval compare` accepts writing runs with each other, and exits 2 when the kinds are mixed.
Without `--only`, `eval` runs the translation and word set as before.

## Settings

| Key | Values | Default |
|---|---|---|
| `write.profile` | `auto`, `email`, `document` | `auto` |
| `write.audience` | audiences above | `general` |
| `write.off` | comma-separated categories | empty |
| `write.email.sentence_words`, `write.document.sentence_words` | 5–100 | 20, 25 |
| `write.email.hard_words`, `write.document.hard_words` | 5–200 | 30, 35 |
| `write.email.paragraph_sentences`, `write.document.paragraph_sentences` | 1–50 | 5, 5 |
| `write.email.body_sentences` | 0–200, 0 = no limit | 5 |
| `write.document.body_sentences` | 0–200, 0 = no limit | 0 |
| `write.email.grade`, `write.document.grade` | 1–20 | 8, 10 |

An empty value resets a key.
