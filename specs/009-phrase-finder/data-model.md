# Data Model: Phrase Finder

Wire shapes: [contracts/http-api.md](contracts/http-api.md). Decisions: [research.md](research.md).

## 1. Input

**PhraseQuery**: lives only while the search runs (FR-016).

| Field | Rules |
|---|---|
| `query` | 1–200 characters after trimming; a word, an expression, a function name or an idea |
| `sentence` | optional, 1–500 characters; when given, `query` is the word or phrase to replace and MUST occur in it (US4) |
| `kinds` | optional subset of `synonym`, `bank`, `phrasing`, `idiom`, `phrasal_verb`, `saying`; empty = all |
| `register` | optional `formal`, `neutral`, `informal` |
| `parts` | `offline` and/or `model`; default `["offline"]` |
| `model` | optional model id, as in 008 |
| `all` | show every sense and the dated and offensive synonyms (default false) |

Not English (R7 of 001's language detection: any Han or Cyrillic character): `invalid_input`,
"Only English is supported".

## 2. Results

**PhraseResult**

| Field | Rules |
|---|---|
| `query` | as given |
| `base_form` | the headword found when the query is an inflected form ("issued" → "issue"), else null |
| `groups` | ordered list of **Group**; synonyms first, then phrase bank, then model kinds in the order phrasing, idiom, phrasal verb, saying |
| `hidden` | number of senses and synonyms left out (cut lists, dated, offensive); 0 with `all` |
| `skipped` | checks that did not run, e.g. `{"check":"synonyms","reason":"no thesaurus installed"}`; `thesaurus switched off: oewn-en` when it is installed but disabled |
| `model` | as in 008 (`id`, `reason`, `notes`, `ms`, `error`); null without the model part |

**Group**

| Field | Rules |
|---|---|
| `kind` | `synonym`, `bank`, `phrasing`, `idiom`, `phrasal_verb`, `saying` |
| `pos` | for synonyms: `noun`, `verb`, `adj`, `adv` |
| `meaning` | synonyms: the sense's definition; bank: the function's description; model kinds: null |
| `example` | synonyms: the sense's first example, if any; otherwise null |
| `function` | bank only: the function id (e.g. `request`) and its name |
| `results` | non-empty list of **Result** |

**Result**

| Field | Rules |
|---|---|
| `text` | the word, phrase or saying; never equal to the query (case-insensitive) |
| `meaning` | required for model kinds and bank phrases; null for synonyms (the group has it) |
| `register` | `formal`, `neutral`, `informal`, `unknown` |
| `labels` | extra marks from the data: `dated`, `offensive`, `US`, `UK`; may be empty |
| `example` | one sentence; required for model kinds and bank phrases; optional for synonyms |
| `source` | `thesaurus`, `phrase_bank`, `model` |
| `confirmed` | idiom, phrasal verb and saying from the model: true when an installed English dictionary has the expression (R5); null otherwise |
| `level` | bank `request` only: politeness 1 (direct) to 4 (most polite) |
| `sentence` | US4 only: the user's sentence with only the marked words replaced |
| `also` | idiom, phrasal verb and saying from the model: at most two further meanings the dictionary lists; left out of the JSON when empty (Follow-ups 3) |

Ordering inside a synonym group: register `unknown`/`neutral`/`formal`, then `informal`, then
`dated`, then `offensive` (edge case "offensive words"). Duplicates (case-insensitive) are removed,
the first kept.

**Checks on model answers** (R4), applied before results are shown:

1. Drop a result whose `text` equals the query or the marked word, or repeats an earlier one
   (compared without case, extra spaces and final punctuation), and a result of a kind that was
   not asked for (also after check 5); at most 3 per kind (2 sayings). For a query of two or more
   words also a result that only adds words to it (Follow-ups 2).
2. Drop a result without `meaning` (ideas) or without `sentence` (US4).
3. US4: drop a result whose `sentence` differs from the user's sentence outside the marked span,
   compared after normalizing spaces and quotes, or whose `text` is not what stands in the span
   (case aside); at most 8 kept.
4. Register filter: drop results whose register differs from the one asked for; `unknown` is
   kept (most synonyms have no mark, R3), so `--register formal` never shows an informal result.
5. Phrasal verb not of the shape "verb + 1–2 particles" (R4): relabelled idiom when the dictionary
   tags it idiomatic, else phrasing.
6. Idiom, phrasal verb, saying: look up `text` (R5) and set `confirmed`; only entries of 2+
   words count, and a saying needs a whole match on an entry of word class `phrase` or
   `proverb`; a saying that is not confirmed is dropped (FR-013); take `register` from the dictionary when it has an
   `informal`/`formal` tag and the model said otherwise.

## 3. Thesaurus data

A catalog dictionary (001) of kind `thesaurus`, id `oewn-en` (R1, R2). Same `.ogdict` SQLite
format, format version 1, with additions that older builds ignore:

- **Meta** gains `kind` = `thesaurus` (absent = `dictionary`).
- **Entry**: one per Open English WordNet lemma and word class; `headword`, `pos`; no
  `variants`.
- **Sense** (in the entry's `structured` body) gains `synonyms`: list of
  `{ "w": word, "r": register?, "l": [labels]? }`. `gloss` is the synset definition, `examples`
  its examples. Senses keep WordNet's order (most common first).
- **Keys**: `headword`, and `form` keys from WordNet's own `Form` list and the English Wiktionary
  forms of the same word class (R3), so inflected forms resolve without the `wikt-en-en`
  dictionary.

Thesaurus dictionaries are not used by `lookup` and spelling (008); `dict list` shows their kind.

## 4. Phrase bank

`crates/core/src/phrase/en/bank.json`, part of the program (FR-009).

**Function**

| Field | Rules |
|---|---|
| `id` | e.g. `contrast`, `request`; unique |
| `name`, `description` | shown to the user |
| `aliases` | other names matched exactly ("thanks" → `appreciation`, "contrasting" → `contrast`) |
| `phrases` | list of **BankPhrase**, at least 4 |

**BankPhrase**: `text`, `meaning`, `register`, `example`, `level` (request only, 1–4).

Matching a query (R6): normalized query equals a function id or alias → that function; else a
phrase `text` contains the query as a whole word sequence → those functions; else edit distance
≤ 1 to an id or alias of at least 5 characters, ≤ 2 for one of at least 8, or a longer or
shorter form of it (queries of at least 5 characters) → that function, with a "Showing …" line.

Starting functions (design inputs §7): `adding`, `comparing`, `contrast`, `cause`, `result`,
`example`, `sequence`, `summary`, `request`, `apology`, `appreciation`, `wishes`, `announcement`,
`reminder`, `agreeing`, `disagreeing`. Added after the merge (research, Follow-ups 4): `opening`,
`introducing`, `next-steps`, `options`, `recommending`, `problem`, `acknowledging`, `absence`.

## 5. Model requests

| Request | Input | Answer (grammar-constrained JSON) |
|---|---|---|
| `ideas` | the idea; kinds asked; register asked | `{"results":[{"kind","text","meaning","register","example"}]}`, at most 3 per kind |
| `replace` | the sentence and the marked words | `{"results":[{"text","register","sentence"}]}`, at most 6 asked, 8 kept |

Each has a worked example (008 S1 finding 2) and `PHRASE_PROMPT_VERSION`. A word query with
`--ai` uses `ideas` with the word as the idea.

## 6. Evaluation set

`crates/core/src/phrase/eval_phrase_v1.json`, run by `offlinegloss eval --only phrase`.

| Item kind | Count | Expected |
|---|---|---|
| `word` | 30 | has synonyms in `oewn-en`; one inflected form per 3 words resolves to the base form |
| `idea` | 20 (12 dev, 8 held out) | rated by the maintainer: meaning, register, real idiom/saying |
| `replace` | 10 (6 dev, 4 held out) | rated by the maintainer: fits the sentence; checked: nothing else changed |

Report: usable answers (SC-004), median and maximum time (SC-003), confirmed share of idioms and
sayings, dropped results by check, and a rating sheet (Markdown table) for SC-005 and SC-006.
