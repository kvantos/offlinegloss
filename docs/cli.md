# `offlinegloss` command reference

User guide for the command-line tool. The authoritative contracts (exact JSON shapes and
stability rules) are [specs/001-dictionary-lookup/contracts/cli.md](../specs/001-dictionary-lookup/contracts/cli.md)
(dictionaries, history, settings) and
[specs/002-local-llm/contracts/cli.md](../specs/002-local-llm/contracts/cli.md) (models,
translation, explanations, evaluation) and
[specs/003-home-server/contracts/cli.md](../specs/003-home-server/contracts/cli.md) (server,
MCP, client options) and
[specs/011-text-structure/contracts/cli.md](../specs/011-text-structure/contracts/cli.md)
(paragraphs, raw text); this page must stay consistent with them.

## Global options

| Option | Meaning |
|---|---|
| `--data-dir <PATH>` | data directory (also `OFFLINEGLOSS_DATA_DIR`) |
| `--json` | one JSON document on stdout, also for errors: `{"error":{"code","message"}}` |
| `--no-history` | do not record this lookup, translation or explanation in the history |
| `--color auto\|always\|never` | colors in human output (`NO_COLOR` is respected) |

`OFFLINEGLOSS_CONFIG` sets the path of `config.toml`. Results go to stdout; progress, hints
and errors to stderr.

## Exit codes

| Code | Meaning | JSON `error.code` |
|---|---|---|
| 0 | success | — |
| 1 | not found (lookup without hits, unknown id, word not in history/favorites) | `not_found` |
| 2 | usage error (bad arguments, empty query, unknown setting, missing `--yes` in a script); a token the server refuses | `usage`, `unauthorized` |
| 3 | network unavailable, download failed, or `server check` cannot reach the server | `network` |
| 4 | data error (corrupt or incomplete file, checksum mismatch, unsupported model file, directory not writable) | `data`, `integrity` |
| 5 | refused (dictionary or model id already exists, non-interactive) | `conflict` |
| 6 | no usable language model (none installed or active, or a build without local AI); a server that cannot be reached, is busy or whose engine is unavailable | `model_needed`, `engine_unavailable`, `busy` |
| 7 | not enough memory to load the model (override with `--force-load`) | `memory` |
| 130 | cancelled with Ctrl-C | `cancelled` |

## Looking up words

```sh
offlinegloss lookup <QUERY> [--lang zh|en|ru] [--limit 20] [--dict <ID>]...
offlinegloss suggest <PREFIX> [--lang zh|en|ru] [--limit 10]
```

The query language is detected from its script (Han → Chinese, Cyrillic → Russian, Latin →
English or pinyin); `--lang` restricts the search to dictionaries of that language, `--dict`
to specific dictionaries. Results are grouped by dictionary in your dictionary order. What
matches, best first:

1. the exact headword;
2. the headword ignoring case, stress marks, ё/е and extra spaces (`КНИ́ГА` → `книга`);
3. a variant spelling, e.g. traditional characters (`圖書館` → `图书馆`);
4. an inflected form (`книгами` → `книга`, shown as `книгами → книга  (instrumental plural)`);
5. pinyin with or without tones and spaces (`tushuguan`, `tu2 shu1 guan3`, `lv4`/`lu:4` for ǜ);
6. only if nothing above matched: headwords starting with the query.

If nothing matches at all, the exit code is 1 and up to 10 suggestions are shown, taken from
the longest beginning of the query that has matches (`библиотекарьь` → `библиотекарь`).

## Dictionaries

```sh
offlinegloss dict catalog [--refresh]       # downloadable dictionaries and their status
offlinegloss dict install <ID>...           # download, verify, install (resumes after interruption)
offlinegloss dict update [<ID>...]          # update installed catalog dictionaries (all by default)
offlinegloss dict list                      # installed, in lookup order
offlinegloss dict info <ID>                 # details incl. license, attribution, source
offlinegloss dict enable <ID> | disable <ID>
offlinegloss dict move <ID> --to <POSITION> # 0 = first
offlinegloss dict remove <ID> [--yes]
offlinegloss dict import <PATH.ifo> [--id <ID>] [--replace]
```

- **Catalog**: fetched from `catalog_url` (default: the project's `dicts-latest` GitHub release)
  and cached; a cache younger than 24 h is reused unless `--refresh`. Offline, the cached
  catalog is shown with a note (`"offline": true` in JSON).
- **Install / update**: every download is checked against the catalog's SHA-256 before it is
  installed; a corrupt download is deleted and nothing changes. Press Ctrl-C to stop — the
  partial download is kept and the same command resumes it. Updating keeps the dictionary's
  position and enabled state.
- **Import**: converts a StarDict dictionary (`.ifo`, `.idx` or `.idx.gz`, `.dict` or
  `.dict.dz`, optional `.syn` synonyms) into the same format as catalog dictionaries. HTML
  articles are shown as plain text. The id defaults to a slug of the dictionary's name. If the
  id exists, you are asked whether to replace it (in scripts: exit 5 unless `--replace`).
  Imported dictionaries are used for every query language.
- `dict remove` asks for confirmation; in scripts pass `--yes`.

## Local AI: translation and explanations

Translation and word explanations run a small language model on your computer. Nothing you
translate or explain leaves the device: these commands make no network connection at all.
They need a binary built with the `local` feature (the default) and an installed model.

### Models

```sh
offlinegloss model catalog [--refresh]      # models you can download; ★ = recommended here
offlinegloss model install <ID>...          # download, verify, install (resumes after Ctrl-C)
offlinegloss model list                     # installed models and their roles
offlinegloss model use <ID> [--for translate|explain|both]
offlinegloss model use <ID> --lang <zh|en|ru>   # use a model for one language
offlinegloss model use --lang <zh|en|ru> --clear
offlinegloss model info <ID>                # details, license, memory needed vs. available
offlinegloss model import <FILE.gguf> [--id <ID>] [--name <NAME>] [--replace]
offlinegloss model remove <ID> [--yes]
```

- **Catalog**: built into the program, replaced by the published `models-v2.json` (release
  `models-latest`) when that is newer. Only `--refresh` goes online; offline you get the
  cached or built-in list with a note. On a 16 GB laptop without a GPU:

  ```
    ID                 NAME                   KIND       SIZE    MEMORY  TIER   SPEED HERE             LICENSE     STATUS
  · qwen3.5-2b-q4km    Qwen3.5 2B (4-bit)     general    1.3 GB  2.4 GB  8 GB   fast (~9.3 words/s)    Apache-2.0  not installed
  ★ gemma-4-e2b-q4km   Gemma 4 E2B (4-bit)    general    3.1 GB  5.1 GB  16 GB  fast (~8.1 words/s)    Apache-2.0  not installed
  · gemma-4-e4b-q4km   Gemma 4 E4B (4-bit)    general    5.0 GB  6.3 GB  16 GB  usable (~4.6 words/s)  Apache-2.0  not installed
  · qwen3.5-4b-q4km    Qwen3.5 4B (4-bit)     general    2.7 GB  5.0 GB  16 GB  usable (~4.5 words/s)  Apache-2.0  not installed
  · madlad400-3b-q4km  MADLAD-400 3B (4-bit)  translate  1.9 GB  3.6 GB  8 GB   fast (~6.8 words/s)    Apache-2.0  not installed
  ```

  - **KIND**: `general` models translate and explain words; `translate` models (MADLAD-400)
    only translate.
  - **TIER**: the smallest machine the model is meant for: `8 GB`, `16 GB` or `>16 GB`
    of total memory, counting what a desktop session already uses.
  - **Marks**: ★ is the recommended model for this machine, · a model that fits it; a model
    without a mark needs more memory than this machine has.
  - **SPEED HERE**: measured on a 16 GB laptop CPU (`fast` ≥ 8 tokens/s, `usable` 4–8,
    `slow` below 4), in words per second. On Apple Silicon the figures are estimates, marked
    `(est.)`, until they are measured.
  - Some models carry a note, shown under the table, before a download and on `model use`
    (for example "Strong for Chinese." for Qwen3.5 4B). Installing a slow model asks first;
    `--yes` skips the question.
  - Installed models that the catalog no longer lists stay usable and are shown as
    `no longer offered`.

- **Install** works like `dict install`: SHA-256 check, `.part` file kept on Ctrl-C and
  resumed by the same command. The first general model becomes the active model; the first
  translation-only model becomes the translation model.
- **Roles**: the active model (`model.active`) explains words and translates. A translation
  model (`translate.model`) takes over translations. `model use <ID>` sets both roles for a
  general model and the translation role for a translation-only model; `--for` picks one.
  A translation-only model cannot explain words (`--for explain` exits 2).
- **Language rules** (`model.by_language`): `model use qwen3.5-4b-q4km --lang zh` sends
  translations from or into Chinese and explanations of Chinese words to that model.
  `model list` shows roles in the ROLE column (`explain`, `translate`, `zh`, …).
- **Import** registers your own GGUF file in place (it is never copied or deleted). The file
  must be complete and of a supported architecture. A chat model needs a chat template; a T5
  model with `<2xx>` language tokens (MADLAD-400) is imported as translation-only. Otherwise
  exit 4 with the reason. The id defaults to `file-<name>`.
- **Remove** deletes a downloaded model's file; an imported model is only unregistered.
  Roles and language rules that named the model are removed, and the command says so.
- **Memory**: before loading, the model's memory need is compared with the memory available
  now. Close to the limit you get a warning (a question on a terminal); above it, exit 7 with
  a hint to use a smaller model. `--force-load` loads anyway.

### Translate

```sh
offlinegloss translate "Я читаю книгу в библиотеке." --to zh
echo "图书馆在哪儿？" | offlinegloss translate --to ru
offlinegloss translate -i                   # interactive: one line = one request
```

- The source language is detected (`--from` to set it). The target is `--to`, else
  `translate.target`; if the text is already in that language, English is used (Russian
  when the default target is English). Text is limited to 10,000 characters.
- The translation is streamed as it is produced; stderr shows `ru → zh · <model>`, with the
  language of the rule when one chose the model (`ru → zh · qwen3.5-4b-q4km (zh)`).
- **Which model**: `--model`, else the rule for the source language, else the rule for the
  target language, else the translation model, else the active model. A model that is
  missing or broken, or a translation model that does not cover the language, is skipped
  with a note (`note: translation model 'madlad400-3b-q4km' is not installed; using
  'gemma-4-e2b-q4km'`). `--json` output names the model and the reason (`model_reason`:
  `explicit`, `lang:zh`, `translate` or `active`).
- A translation-only model translates one sentence at a time and keeps paragraph breaks.
- Interactive session commands: `:to <lang>`, `:from <lang>|auto`, `:unload`, `:quit`. The
  model stays loaded and is unloaded after `model.idle_unload_secs` without a request. When
  a line needs another model (a language rule), the session says `loading <id> (<reason>)…`
  and keeps one model loaded at a time.
- Ctrl-C stops the output (`[cancelled]`, exit 130); a cancelled translation is not saved.

### Explain a word

```sh
offlinegloss explain книгами --context "Он пришёл домой с книгами." [--lang en]
```

Shows the dictionary entries first, then `── AI explanation (<model>) ──` with base form,
part of speech, pronunciation, the meaning in your sentence (only with `--context`), up to 4
senses, up to 2 examples and a note. The installed dictionaries are given to the model as
reference, and the dictionary's headword wins over the model's. If the word is in no
installed dictionary, the explanation is marked `(not backed by a dictionary)`. If the model's
answer cannot be read as a structured explanation, its text is shown as
`(unstructured answer)`. Limits: word 100 characters, context 1,000. Without a model, the
dictionary entries are still printed and the command exits 6.

The model is `--model`, else the rule for the word's language if it names a general model,
else the active model. Translation-only models never explain words: with only such a model
installed, the dictionary entries are printed and the command exits 6.

### Evaluate a model

```sh
offlinegloss eval [--model <ID>] [--only translate|explain|write|phrase] [--limit N] [--out <DIR>]
offlinegloss eval compare <REPORT> <REPORT>... [--out <DIR>]
```

Runs the built-in evaluation set (v1: 90 sentences translated into both other languages,
30 per direction, and 30 words to explain) and writes a Markdown report, a JSONL file and a
summary (default `<data>/eval/<time>-<model>.md`, `.jsonl`, `.summary.json`). The summary shows, per direction, how often the
output was in the target language, time to first token and tokens per second, and per word
language how often the explanation was structured. The report has an empty `rating` column
for a bilingual reviewer. `--limit N` is a quick check with N items per direction. Ctrl-C
stops after the current item and writes a report marked incomplete (exit 130). A
translation-only model runs the translations only; its summary says words are not supported.

`--only write` runs another set, for the writing check: 42 short texts with known problems, 18
reports with and without repeated sections, 20 sentences with and without grammar mistakes, and 30
sentences that need another wording. The summary shows the missing parts found, false ones, tone,
intent, grammar and time, separately for the texts the prompts were tuned on (`dev`) and the others
(`held out`). The report has an empty `Rating` column for the wordings. Writing runs can only be compared with writing runs.

`--only phrase` runs the set for the phrase finder: 30 words for the thesaurus, 10 inflected forms,
20 ideas and 10 sentences with a marked word, again split into `dev` and `held out`. The summary
shows words with synonyms, forms resolved, usable answers, time per idea and per sentence, and how
many idioms, phrasal verbs and sayings a dictionary confirmed. The rating sheet has one block per
result, with `Meaning`, `Register` and `Real` (ideas) or `Fits` (sentences) to fill in.

`eval compare` puts two or more runs side by side, one column per model, and writes
`<time>-compare.md`. A REPORT is a `.summary.json` file or a report (`.md`, `.jsonl` or the
name without extension) next to one. Runs of different eval set versions cannot be compared
(exit 2); a report without a summary (made by an older version) exits 4.

```
| Direction | madlad400-3b-q4km | gemma-4-e2b-q4km | gemma-4-e4b-q4km |
|---|---|---|---|
| zh → en | 30/30 · 0.4 s · 8.9 t/s | 30/30 · 1.4 s · 11.1 t/s | 30/30 · 2.7 s · 6.2 t/s |
| Words zh | not supported | 10/10 structured · 24.5 s | 10/10 structured · 43.7 s |
```

`translate`, `explain` and `eval` share `--model <ID>`, `--force-load` and `--threads <N>`.

## Checking your own English text

```sh
offlinegloss write check --file mail.txt
offlinegloss write check "We will utilize the new tool in order to make reports."
some-program | offlinegloss write check [--profile email|document]
```

Shows the text with numbered highlights, the reason for each finding and a simpler word where
there is one. It needs no model and no network, and it never changes or stores the text. Findings
are advice: the exit code is 0 with or without them.

It looks for long and hard sentences, too long paragraphs, simpler words, filler words and adverbs, passive voice, vague
words, spelling, mixed dates, numbers and spellings, unexplained abbreviations, and list items of
different forms. For emails it also checks the subject line, greeting, closing, length, `!` and
words that sound like an order.

- **Profile**: a text that starts with `Subject: …` is checked as an email, every other text as a
  document with longer limits. `--profile` chooses one.
- **Spelling** needs the English–English dictionary: `offlinegloss dict install wikt-en-en`.
- Plain text, Markdown or Org, up to 100,000 characters. Code, tables, quoted lines (`>`), links,
  addresses and paths are skipped. The file name tells the format (`.md`, `.org`, `.txt`), or
  `--format plain|markdown|org`; without either it is Markdown.
- **Paragraphs**: in an email more than 5 sentences are too long, in any other text more than 200
  words (350 characters in Chinese). The finding names the best place for a new paragraph. The limits
  are [settings](#settings).
- **Russian and Chinese** texts are checked for too long paragraphs only, and without `--ai`. Style,
  spelling and grammar are for English; the last line of the check says so.
- `--json` prints every finding with its category, reason, suggestions and position in characters.

### With the language model: `--ai`

```sh
offlinegloss write check --file mail.txt --ai
offlinegloss write check --file mail.txt --ai --intent request --audience manager
```

The instant findings come first. Then the model you use for explanations reads the text, and its
results appear one after another:

- **Missing parts**: what this kind of text needs but does not have, such as the date in a request
  or the contact in an announcement, with phrases to use.
- **Main message**: which sentence it is, and whether it comes too late. Use `--indirect` when you
  put it late on purpose.
- **Tone**: words that sound wrong for this reader.
- **Repeated sections**: in a report with several headings, two sections that say the same. A
  summary or conclusion may repeat the others.
- **Grammar**: articles, agreement, tenses and prepositions, with the corrected sentence.

| Option | Meaning |
|---|---|
| `--intent` | `email`, `request`, `introduction`, `announcement`, `apology`, `reply`, `out-of-office` or `report`. Without it, the model proposes one, which takes a few seconds longer and can be wrong |
| `--audience` | `co-worker`, `manager`, `external` or `general` (default) |
| `--model`, `--threads`, `--force-load`, `--local` | as for `explain` |

A 200-word email takes about a minute on a laptop without a graphics card. Ctrl-C stops the model;
the findings already shown stay. At most 30,000 characters.

### Long texts, chosen checks and sections

A text over 10,000 characters is read part by part, which takes minutes: about 25 for a
30,000-character report on a laptop. The check says first how many requests it makes and about how
long they take, then shows each step:

```text
Reading in 89 requests (14 tone parts, frame, pairs, grammar). About 26 minutes. Ctrl-C stops and keeps what is found.
[34/89] grammar · section 7 “Cloud costs” · about 12 minutes left
```

- Missing parts and the main message are judged from the start and the end of the text, where a
  report has its goal and its next steps. Evidence counts when it is there or when the text has
  figures elsewhere. A next step in the middle of a long report is not seen.
- Tone: in each part of up to 2,000 characters the model names the harshest sentence and then judges
  it alone. So harsh sentences are found, at most one per part, but not a tone that is too casual or
  too formal. A tone or grammar finding says which section it is in.
- Repeated sections: the six most alike pairs of sections are compared, by their words and figures.
- **Without headings** the text is read by its paragraphs, and every finding names its paragraph.
  Repeats are looked for between groups of neighbouring paragraphs. The main message is then marked
  as uncertain: in our test reports the model found only one of three late ones.
- What could not be read is listed at the end as `not read: …`, checks that did not run as
  `not run: …`, so that no finding is never mistaken for no problem.

To make it shorter, choose what to check:

```sh
offlinegloss write sections --file report.md
offlinegloss write check --file report.md --ai --only spelling,grammar
offlinegloss write check --file report.md --ai --section 3 --section "Cloud costs"
offlinegloss write check --file report.md --ai --paragraph 7 --paragraph 12-15
```

| Option | Meaning |
|---|---|
| `--only` | run only these checks, by the names in the summary (`simpler_word`, `grammar`, `tone`, …). `write.off` is not used then. A check that needs the model without `--ai` is named in a `not run` line |
| `--section` | check only this section, by number or heading, as `write sections` lists them; repeatable. Up to 30,000 characters of chosen sections in a text of any length. Missing parts and the main message need the whole text and are not run |
| `--paragraph` | the same for paragraphs, by number or range, as [`text structure`](#paragraphs-and-raw-text) lists them; not together with `--section` |

`write sections` lists the sections with their numbers and lengths, instantly. `--only`,
`--section` and `--paragraph` also work without `--ai` and in `write review`.

What to expect from the model:

- It only points at words that are in your text; anything else it says is dropped. It does not
  rewrite the text.
- It can still be wrong or miss something, so read its findings as questions, not as corrections.
  On our 42 short test texts, Gemma 4 E2B found 30 of 32 missing parts and reported a false one in 2
  of 16 complete texts. Real texts are longer and less tidy, so expect worse. Qwen3.5 4B is about as
  good, better at tone, and takes about 60 % longer.
- It does not know the facts. It cannot tell whether a figure, a name or a date is right, and it does
  not judge the order of your arguments or whether a paragraph convinces.

### Other wordings for one place

```sh
offlinegloss write wordings --file mail.txt --finding 3
offlinegloss write wordings --file mail.txt --quote "in order to" --problem "too long"
```

Prints up to three other wordings for the sentence around that place, one per line. `--finding` is
the number that `write check` shows without `--ai`; `--quote` names any words of the text. Missing
facts appear as `[day, time]`, if `--problem` says what is missing in a full sentence ("The text does
not say by when you need it."); wordings with a new date, figure or name are left out. For a vague
word such as "soon", only wordings with such a gap are shown. The model can
still change the meaning, so read them before you use one. The file is not changed.

### Going through the findings

```sh
offlinegloss write review --file mail.txt
offlinegloss write review --file mail.txt --out mail-new.txt --ai
```

Shows one finding after another and asks what to do:

| Key | What it does |
|---|---|
| `1`, `2`, … | use this suggestion; for a too long paragraph, start a new one at this place |
| `e` | type your own text for the marked words; `-` removes them |
| `w` | ask the language model for other wordings of the sentence, which get numbers too |
| `d` | dismiss: later checks hide this finding until you change its sentence. For an unknown word you can choose "all texts", which adds it to your own words |
| `s` or Enter | skip |
| `q` or Ctrl-C | stop here |

At the end it lists the changes and asks whether to save. Without a `y`, the file stays as it was. If
another program changed the file meanwhile, it is not overwritten, and you can save to another file.

`write check` says how many findings are hidden; `--show-hidden` shows them, and in a review `r`
restores one.

```sh
offlinegloss write words list | add <WORD>... | remove <WORD>...
offlinegloss write dismissed count | clear [--yes]
```

Your own words are stored as a plain list. Dismissed findings are stored only as keyed hashes: no text
can be read from them. Someone with your data folder could still test whether a sentence they already
know was dismissed.

## Paragraphs and raw text

Three commands for English, Russian and Chinese texts of up to 100,000 characters. They are instant and
need no model and no network, and they run on this machine even when a server is set. The text comes
from `--file`, an argument or standard input, as in `write check`; `--format` works as there.

### The paragraphs of a text

```
$ offlinegloss text structure --file report.md
Response times
  1      96 characters   In 2026 we received 18,400 requests, 22 % …
  2      51 characters   The busiest month was October, with 2,100 requests.
Billing system
  3   list, 2 items      Invoices are sent on the first of the …

3 paragraphs · 2 headings · English
```

Use the numbers in `write check --paragraph`. In a long block without blank lines the paragraphs are
assumed by their words and marked `~`.

### Repairing raw text, such as OCR output

```
$ offlinegloss text repair --file scan.txt --out clean.txt
$ offlinegloss text repair --file scan.txt --list
ID  LINE  CHANGE         WORDS                  REASON
c1  1     join_word      sec- / ond → second    The word was split at the end of a line.
c2  2     join_lines     room / was → room was  The sentence goes on in the next line.
c3  5     page_number    17                     A number alone on its line.
```

Puts lines and split words together and takes out page numbers and lines without words. It changes no
word: misread letters stay. Without `--out` or `--replace` the text is printed, and the file stays as it
was.

| Option | Meaning |
|---|---|
| `--list` | the changes with their reasons instead of the text; `?` marks doubtful ones |
| `--refuse` | leave out these changes: ids of the list or a kind, `c12,move_caption` |
| `--review` | decide on the doubtful changes one by one, then save |
| `--out`, `--replace` | save to a new file, or to the file that was read (asks first; `--yes` in a script) |

With the dictionaries of the language installed, it knows more split words from words with a hyphen.

What to expect: in our damaged test texts it put more than 99 % of the split words together and took out
95 to 100 % of the page numbers and noise. Three limits:

- When the scan lost both blank lines and indents, about one paragraph start in eight cannot be seen.
- A line that may be noise or text stays, and the summary counts such lines.
- Two columns side by side are not taken apart. Lines with a wide gap at the same place stay as they
  are and are listed. Where the scan left only one space between the columns, they cannot be seen and
  the sentences get mixed, so scan each column by itself.

### Where a new paragraph could start

```
$ offlinegloss text breaks --file note.txt
b1  before “They stand close to the engine …”
    Here the text turns to “engine, boat”.
b2  before “Every spring the hull is cleaned, …”
    The text turns from “engine, boat” to “dark, bread, daughter”.
2 places. Take them over with --review, or with --accept
```

For texts without blank lines and for too long paragraphs. `--review` asks for each place,
`--accept 1,3` or `--accept all` takes places over, and `--out` or `--replace` saves. Only blank lines
are added.

The places are found by the words on both sides, not by understanding the text. In long articles 41 to
54 % of them were exactly where the author had started a paragraph, in our emails, reports and notes
59 to 75 %. So read each one before you accept it.

### Languages

A text in another language is refused, and the message names the three supported ones. Bulgarian is taken
for Russian, because it has no letter of its own. A paragraph in another language inside a longer text
is read by the rules of the whole text.

## Finding other ways to say something

```sh
offlinegloss phrase issue                              # synonyms, by sense
offlinegloss phrase request                            # phrase bank: from direct to most polite
offlinegloss phrase "start again from the beginning" --ai
offlinegloss phrase address --in "We need to address the billing problem." --ai
offlinegloss phrase --functions                        # the phrase bank's functions
```

Finds synonyms for a word or expression, polite and formal ways to do something in writing
(ask, thank, refuse, remind, introduce, recommend, report a problem: the *phrase bank*), and, with `--ai`, other phrasings of an idea,
idioms, phrasal verbs and sayings. Each result has its register (`formal`, `neutral`,
`informal`), and model results a meaning and an example. English only.

| Option | Meaning |
|---|---|
| `<QUERY>` | a word, an expression, a phrase bank function or an idea in a few words (up to 200 characters; for a text use `write check`) |
| `--in <SENTENCE>` | the sentence the word stands in: synonyms of the right word class, and with `--ai` replacements that fit the sentence |
| `--kind <K>` | only `synonym`, `bank`, `phrasing`, `idiom`, `phrasal-verb` or `saying`; repeatable. Only model kinds imply `--ai` |
| `--register <R>` | only `formal`, `neutral` or `informal` results; synonyms without a register mark stay |
| `--ai` | also ask the language model |
| `--all` | every sense, and dated and offensive synonyms |
| `--functions` | list the phrase bank functions with their number of phrases |

```
$ offlinegloss phrase "start again from the beginning" --ai
Nothing found offline.
Asking gemma-4-e2b … (Ctrl-C to stop)

PHRASINGS (AI)
 begin again                   neutral   start once more from the start
   "The file was corrupted, so we had to begin again."
IDIOMS (AI)
 go back to the drawing board  informal  start planning again after a failure
   "The client rejected the design, so it's back to the drawing board."
PHRASAL VERBS (AI)
 start over                    neutral   begin a process again
   "The upload failed, so I had to start over."
 go back over                  neutral   look at or do something again from the start
   "Let's go back over the plan before we begin again."  (not confirmed)
```

- Synonyms need the thesaurus: `offlinegloss dict install oewn-en` (12 MB download, 61 MB
  installed); after `dict disable oewn-en`, `dict enable oewn-en` brings them back. Inflected forms (`issues`, `began`) find their base form. The phrase bank is part of
  the program and needs nothing.
- An idiom, phrasal verb or saying is *confirmed* when an installed English dictionary
  (`wikt-en-en`) lists it; otherwise it is marked `(not confirmed)`. A saying no dictionary lists is
  not shown.
- With `--in` and `--ai`, the model gives replacements for the word and shows the whole sentence
  with each; a replacement that changes anything else in the sentence is dropped. Grammar around the
  word is not checked: "help me understand" does not take "explain" instead of "help".
- The model part takes about 40 seconds for an idea and 10 seconds for a sentence on a laptop
  CPU with Gemma 4 E2B. A small model is sometimes wrong: read the meaning before you use it. When
  the dictionary lists an expression with other meanings too, a line `also in the dictionary:
  …` names up to two of them. One can be the given meaning in other words.
- Nothing is written to the history. With `--ai` the options of `explain` apply (`--model`,
  `--server`, `--local`, …); a home server gets only the model part.
- No results and no `--ai`: on a terminal, `Ask the model? [y/N]`.
- `--json` prints the same shape as the HTTP API ([api.md](api.md#post-v1phrase)).

## Home server

One machine runs `offlinegloss serve`; other devices use its model for `translate` and
`explain`, AI assistants use it through MCP, and programs through the
[HTTP API](api.md). Setup, remote access, the token and running it as a service:
[server.md](server.md).

### On the server

```sh
offlinegloss serve [--listen <ADDR:PORT>]... [--queue-wait <SECS>] [--no-auth] [--quiet]
                   [--engine local|ollama] [--ollama-url <URL>] [--ollama-model <NAME>]
                   [--ollama-translate-model <NAME>]
offlinegloss server token [--new]
```

- `serve` listens on `127.0.0.1:7737` (this machine only); `--listen 0.0.0.0:7737` for the
  home network. It prints its addresses, engine, models, dictionaries and the MCP address,
  then one log line per request (time, operation, status, duration, model; never the text).
  Ctrl-C stops it.
- A translation or explanation waits up to `--queue-wait` seconds (default 10) while another
  one runs, then gets `busy`.
- `--engine ollama --ollama-model <NAME>` lets [Ollama](https://ollama.com) generate;
  `--ollama-translate-model` uses another model for translations. Without a model: exit 2.
  The `--ollama-*` options need `--engine ollama` (or `server.engine = "ollama"`).
- `server token` prints the access token (created on the first `serve`); `--new` replaces it
  (restart running servers). `--no-auth` is only allowed while listening on `127.0.0.1` or
  `[::1]`.
- Errors: port in use → exit 4; `--no-auth` on a network address → exit 2.

### On a client

```sh
offlinegloss config set remote.url http://192.168.1.20:7737
offlinegloss config set remote.token <TOKEN>
offlinegloss server check [<URL>] [--token <T>]
offlinegloss translate "Я читаю книгу." --to zh          # runs on the server
offlinegloss translate --local "Я читаю книгу." --to zh  # this machine's model
```

- `phrase` finds synonyms and the phrase bank on this machine; with `--ai` only the model part goes
  to the server. Server unreachable or too old: the offline results stay, then a message (exit 6).
- `write check` and `write review` always check the rules on this machine; only with `--ai`, and
  for `write wordings`, is the text sent to the server. This machine's `write.*` settings count.
- A server older than this client cannot check long texts or choose checks, sections or paragraphs; the rule
  findings are shown, then `the server is older than this client; update it …`. While a long check
  runs on a server, others can still translate in between.
  Server unreachable or too old: the rule findings stay, a message says what is missing (exit 6).
- With `remote.url` set, `translate` and `explain` run on the server; the header shows it
  (`ru → zh · gemma-4-e2b-q4km @ 192.168.1.20:7737`) and `--json` output has `"server"`.
  `--server <URL>` and `--token <T>` use another server for one command, `--local` this
  machine's models. `--force-load` and `--threads` apply to local models only (exit 2 with a
  server).
- `lookup`, `suggest` and the dictionary part of `explain` always use the local
  dictionaries.
- Server unreachable: `server http://… is unreachable; translating needs the server or a
  local model (use --local)`, nothing translated, exit 6;
  `explain` still prints the local dictionary entries. A refused token: exit 2 with how to
  set the right one. A plain `http://` address on another machine prints a warning once per
  command (use https, see [server.md](server.md)).
- Ctrl-C stops the output at once and cancels the request on the server (exit 130).
- `server check` shows reachability, token, versions, engine, models, dictionaries and
  operations; unreachable → exit 3.
- Translations and explanations made on a server are recorded in this machine's history;
  `history list` and `history show` add `via <host:port>`.

### AI assistants (MCP)

```sh
offlinegloss mcp [--server <URL>] [--token <T>] [--local]
```

Runs an MCP server over stdin/stdout for an AI assistant (Claude Code, GitHub Copilot, …) to
start: tools `lookup`, `suggest`, `translate`, `explain`, `check_text`, `list_sections`,
`suggest_wordings`, `find_phrases` and `info`. It uses this machine's dictionaries and writing rules, and a model like `translate` does
(on `remote.url` when set).
stdout carries only the protocol; messages go to stderr. A running `serve` offers the same
tools at `http://<server>:7737/mcp`, behind the token. Setup for each assistant:
[server.md](server.md#ai-assistants-mcp).

## History and favorites

```sh
offlinegloss history list [--kind all|lookup|translate|explain] [--search <TEXT>] [--limit 50]
offlinegloss history show <ID>              # one translation or explanation in full
offlinegloss history delete <QUERY> [--lang <L>] | --id <ID>
offlinegloss history clear [--yes]
offlinegloss fav add <QUERY> [--lang <L>] [--dict <ID> --headword <WORD>] | --id <ID>
offlinegloss fav remove <QUERY> [--lang <L>] [--dict <ID> --headword <WORD>] | --id <ID>
offlinegloss fav list
```

Every lookup that finds something is recorded once per word and language, with a count and
the time of the last lookup; pinyin lookups are recorded as Chinese. Completed translations
and explanations are recorded too, each as its own item with a number (`translate #3`,
`explain #4`); `history list` merges both kinds by time. Clearing the history never removes
favorites, neither starred words nor starred translations and explanations. A favorite can
point to one dictionary entry (`--dict` + `--headword`); if that dictionary is removed, the
favorite stays and is marked "dictionary not installed".

## Settings

```sh
offlinegloss config get <KEY>
offlinegloss config set <KEY> <VALUE>      # empty value resets catalog_url / data_dir / model.* / server.* / remote.* / write.*
```

| Key | Values | Default |
|---|---|---|
| `history.enabled` | `true` / `false` | `true` |
| `output.color` | `auto` / `always` / `never` | `auto` |
| `catalog_url` | `https://…` (plain `http://` only for localhost) | `dicts-latest` release |
| `data_dir` | absolute path | platform data directory |
| `model.active` | installed general model id (empty = none) | first installed general model |
| `translate.model` | model for translations (empty = the active model) | first installed translation-only model |
| `model.by_language.zh` (`.en`, `.ru`) | model for texts and words in that language (empty = no rule) | none |
| `model.catalog_url` | `https://…` (plain `http://` only for localhost) | `models-latest` release |
| `model.idle_unload_secs` | seconds without a request before the model is unloaded (0 = never) | `300` |
| `model.threads` | CPU threads, 0 = physical cores (at most 8) | `0` |
| `model.context` | context length in tokens, 0 = default for the device | `0` |
| `translate.target` | `zh` / `en` / `ru` | `en` |
| `explain.lang` | language of explanations: `zh` / `en` / `ru` | `en` |
| `server.listen` | `serve` addresses, comma-separated (`0.0.0.0:7737`) | `127.0.0.1:7737` |
| `server.queue_wait_secs` | seconds a request waits for the model before `busy` (0–300) | `10` |
| `server.engine` | `local` / `ollama` | `local` |
| `server.ollama_url` | Ollama's address | `http://127.0.0.1:11434` |
| `server.ollama_model` | Ollama model (needed with `ollama`) | none |
| `server.ollama_translate_model` | Ollama model for translations | `server.ollama_model` |
| `remote.url` | server for `translate`, `explain`, `write … --ai`, `write wordings`, `phrase --ai` and `mcp` (`http(s)://host:port`) | none |
| `remote.token` | that server's token; `config get` shows `(set)`, `--reveal` the token | none |
| `write.profile` | usual kind of text: `auto`, `email` or `document` | `auto` |
| `write.audience` | usual reader: `co-worker`, `manager`, `external` or `general` | `general` |
| `write.off` | checks that are switched off, comma-separated (see below) | none |
| `write.email.sentence_words`, `write.document.sentence_words` | words in a sentence before it is long (5–100) | `20`, `25` |
| `write.email.hard_words`, `write.document.hard_words` | words in a sentence before it is hard to read (5–200) | `30`, `35` |
| `write.email.paragraph_sentences`, `write.document.paragraph_sentences` | sentences in a paragraph, 0 = no limit (0–50) | `5`, `0` |
| `write.email.paragraph_words`, `write.document.paragraph_words` | words in a paragraph, 0 = no limit (20–2,000); in Chinese 1.75 characters count as one word | `0`, `200` |
| `write.email.body_sentences`, `write.document.body_sentences` | sentences in the whole text, 0 = no limit (0–200) | `5`, `0` |
| `write.email.grade`, `write.document.grade` | school grade a long sentence may need (1–20) | `8`, `10` |

Names for `write.off`: `long_sentence` (also covers long paragraphs), `long_paragraph`, `hard_to_read`, `simpler_word`, `filler`, `passive`, `harsh`, `vague`, `spelling`, `mechanics`, `consistency`, `parallelism`, `redundant`, `structure`, `missing_part`, `main_message`, `tone`, `grammar`, `report` (repeated sections). `filler` includes adverbs. The summary of `write check` names what is off.

```sh
offlinegloss config set write.off passive,filler
offlinegloss config set write.email.sentence_words 25
```

## Scripting examples

```sh
offlinegloss --json lookup книгами | jq -r '.hits[0].entry.headword'      # книга
offlinegloss --json dict list | jq -r '.dictionaries[] | select(.enabled) | .id'
offlinegloss --json history list --limit 10 | jq -r '.items[].query'
offlinegloss --json translate "图书馆在哪儿？" --to en | jq -r .text
offlinegloss --json explain книгами | jq -r '.explanation.senses[]'
```
