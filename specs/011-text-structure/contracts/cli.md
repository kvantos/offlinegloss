# Contract: CLI

Everything of [008](../../008-writing-assistant/contracts/cli.md) and
[010](../../010-long-texts/contracts/cli.md) stays. JSON shapes: [http-api.md](http-api.md). Exit
codes as before. All `text` commands are instant and work without a model.

## Shared options

| Option | Commands | Meaning |
|---|---|---|
| `[TEXT]`, `--file <PATH>` | `text …` | as in `write check`; default: standard input |
| `--format <plain\|markdown\|org>` | `text …`, `write check`, `review`, `sections`, `wordings` | default: from the file name, else Markdown |

## `text structure`

```
offlinegloss text structure --file report.org
```

```
Response times
  1   212 characters   In 2026 we received 18,400 requests, 22 % …
  2   340 characters   The busiest month was October, with …
Billing system
  3   list, 5 items    Invoices are sent on the first …

3 paragraphs · 2 headings · English
```

A paragraph that is only assumed is marked `~`, and a last line explains it: `~ no blank lines in
this part; the paragraphs are assumed`.

## `text repair`

```
offlinegloss text repair --file scan.txt [--out <PATH> | --replace] [--list] [--refuse <ID|KIND,…>]
```

- The repaired text goes to standard output, the summary to standard error:

```
976 lines joined · 294 split words joined · 24 page numbers and 78 noise lines taken out · 11 captions moved
31 changes are doubtful, 47 lines may be noise and were kept. See them with --list
```

- `--list` prints the changes instead of the text: id, line, kind, `?` for doubtful, words, reason.
- `--refuse c12,c40,move_caption` leaves these changes out.
- `--out` writes a new file and refuses an existing one. `--replace` changes the original after a
  question in a terminal; without a terminal it needs `--yes`.
- `--review` goes through the doubtful changes one by one (`a` accept, `s` refuse, `A` accept all,
  `q` stop), then asks where to save, as `write review` does.
- Nothing to repair: `This text needs no repair.`, exit 0, the text unchanged on standard output.

## `text breaks`

```
offlinegloss text breaks --file note.txt [--review | --accept <N,…|all>] [--out <PATH> | --replace [--yes]]
```

```
b1  before “The developer must be fresh …”
    The text turns from “lens, focus” to “developer, bath”.
```

`--accept` takes numbers or ids (`2`, `b2`). `--review` asks for each proposal and saves only after a
file is named, or a yes with `--out` and `--replace`. `--out` never writes over a file. `--accept` without `--out` or
`--replace` prints the text. No proposals: a line saying so, exit 0.

## `write check`, `write review`

| Option | Meaning |
|---|---|
| `--paragraph <N\|N-M>` | check only these paragraphs; repeatable; not together with `--section` |
| `--only long_paragraph` | new name for `--only` and `write.off` |
| `write.email.paragraph_words`, `write.document.paragraph_words` | new settings: words in a paragraph, 0 or 20–2,000; `0`, `200`. 0 = no limit. Chinese: 1.75 characters count as one word |
| `write.email.paragraph_sentences`, `write.document.paragraph_sentences` | now 0–50; `5`, `0` (was `5`, `5`) |

- In a text of more than one paragraph every finding names its place: `paragraph 7 “The busiest
  month …”`, with the heading before it if there is one.
- In an email `long_paragraph` means more than 5 sentences, in any other text more than 200 words
  (Chinese: 350 characters). `--profile` chooses, as before.
- `long_paragraph` shows its best break: `A new paragraph could start at “The developer must …”: …`.
  In `review`, the numbers `1`–`3` choose a break: a blank line in place of the white space there.
  For Russian and Chinese there is no `[w]ordings`, and the summary names the language instead of a grade.
- Russian and Chinese texts are accepted without `--ai`. The last line always says: `Only the
  paragraphs were checked. Style, spelling and grammar are checked in English texts only.`
- The main message of a long text without headings is shown with `(uncertain: the text has no
  headings)`.
- Raw OCR text: `This looks like raw OCR text; "offlinegloss text repair" can put its lines and
  words together.`
- A block divided for the check: `This text has no paragraphs; it was read in 9 assumed ones. The
  text itself is unchanged.` If other parts have paragraphs, it begins with `Part of this text`.
