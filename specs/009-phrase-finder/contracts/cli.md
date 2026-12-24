# Contract: CLI — `offlinegloss phrase`

Global options, exit codes and the JSON error shape are those of
[001](../../001-dictionary-lookup/contracts/cli.md),
[002](../../002-local-llm/contracts/cli.md) and [003](../../003-home-server/contracts/cli.md).
`--json` prints the HTTP response ([http-api.md](http-api.md)). Nothing is written to the history
(FR-016).

```
offlinegloss phrase <QUERY> [--in <SENTENCE>] [--kind <K>]... [--register <R>] [--ai] [--all]
offlinegloss phrase --functions
```

| Option | Meaning |
|---|---|
| `<QUERY>` | a word, expression, function name or idea, 1–200 characters; quote ideas with spaces |
| `--in <SENTENCE>` | the sentence `QUERY` stands in; asks for replacements that fit it (US4). `QUERY` not in it: exit 2 |
| `--kind <K>` | `synonym`, `bank`, `phrasing`, `idiom`, `phrasal-verb`, `saying`; repeatable |
| `--register <R>` | `formal`, `neutral`, `informal` |
| `--ai` | also ask the model (phrasings, idioms, phrasal verbs, sayings; with `--in`, replacements) |
| `--all` | every sense, and dated and offensive synonyms |
| `--functions` | list the phrase bank functions with description and number of phrases |

With `--ai`, the options of `explain` apply: `--model`, `--force-load`, `--threads`, `--server`,
`--token`, `--local`. Without `--ai`, they exit 2, naming `--ai`. `--kind` with only model kinds
implies `--ai`.

Errors (exit 2): empty query, more than 200 characters ("for a text, use `write check`"), not
English, `--in` without the word.

## Output

```
$ offlinegloss phrase issues
Showing results for "issue".
note: 5 more left out (--all shows them: further senses, dated and offensive words)
SYNONYMS
 noun  one of a series published periodically
       number
 noun  some situation or event that is thought about
       topic · subject · matter
 …
 verb  prepare and issue for public distribution or sale
       publish · bring out · put out · release
 …
Phrases and idioms need the model: add --ai.
```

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
 start from square one         informal  begin again from the very beginning
   "The client said no, so we are back to square one."
PHRASAL VERBS (AI)
 start over                    neutral   begin a process again
   "The upload failed, so I had to start over."
 go back over                  neutral   look at or do something again from the start
   "Let's go back over the plan before we begin again."  (not confirmed)

AI results can be wrong; "not confirmed" means no installed dictionary lists it.
Sayings are shown only when a dictionary lists them.
```

```
$ offlinegloss phrase request
PHRASE BANK · request — asking someone to do something, from direct to most polite
 1 Please …                              neutral   a direct request
     "Please send me the report by Friday."
 2 Could you …?                          neutral   a polite request; asks whether the person can
     "Could you send me the report by Friday?"
 3 Would you mind …ing?                  neutral   a polite request that is easy to refuse
     "Would you mind sending me the report by Friday?"
 4 I would be grateful if you could …    formal    a very polite request, a little more formal
     "I would be grateful if you could send the report by Friday."
```

Phrase bank results show the meaning after the register and the example on the next line, like
the model's results (T029).

```
$ offlinegloss phrase address --in "We need to address the billing problem." --ai
SYNONYMS
 verb  deal with a problem
       tackle · handle · take on
Asking gemma-4-e2b … (Ctrl-C to stop)

REPLACEMENTS (AI)
 deal with  neutral   We need to deal with the billing problem.
 tackle     neutral   We need to tackle the billing problem.
 resolve    formal    We need to resolve the billing problem.

AI results can be wrong; only replacements that change nothing else in the sentence are shown.
```

With `--in`, the synonyms are those of the word class a cue before the word shows ("to" or a
modal verb: verb; an article or possessive: noun), all classes otherwise; without `--ai` they are
followed by "Fit to the sentence was not checked: add --ai." `--in` with only model kinds other
than `phrasing` exits 2: the model gives replacements, which are of kind `phrasing`.

- When the dictionary lists a model expression with further meanings, a line below the example
  names up to two: `also in the dictionary: to subtract something`.
- Results go to stdout; notes (base form, hidden count, loading, skipped parts) to stderr. A
  sense without synonyms in WordNet is not shown.
- Register words and `(AI)`, `(not confirmed)` are text, not only color.
- Without a thesaurus: `No thesaurus installed: offlinegloss dict install oewn-en` on stderr; phrase
  bank results still shown; exit 0.
- No results at all and no `--ai`: on a terminal, `Ask the model? [y/N]` (FR-011); otherwise a hint
  to add `--ai`; exit 0.
- With a server configured, offline results come from local data when the thesaurus is installed;
  the model part goes to the server (FR-021). Server without the `phrase` operation: offline
  results, then "the server at URL (OfflineGloss X) does not offer phrase search; update
  OfflineGloss on the server", exit 6. Unreachable server: offline results, then "server URL is
  unreachable; phrase search with the model needs the server or a local model (use --local)",
  exit 6. With `--json` the error is `model.error` and the offline results stay.

## `eval --only phrase`

Runs the evaluation set (data-model.md §6) with the chosen model and writes the report and the
rating sheet next to the other eval reports.
