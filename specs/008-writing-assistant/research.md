# Research: Writing Assistant

Decisions for [plan.md](plan.md). Each: decision, rationale, alternatives.

## S1. Spike: can laptop-size models do the model part?

**Setup (2026-12-15)**: 16 GB laptop, no GPU, 4 threads, the project's own `offlinegloss-llama`
engine, temperature 0. 30 synthetic texts with planted problems ([spike-cases.json](spike-cases.json)):
18 to develop the prompts, 12 **held out**, written after the prompts and run with the checks of R4
already fixed. 20 sentences for grammar, 8 for wordings.

| | Gemma 4 E2B | Qwen3.5 4B | Qwen3.5 2B |
|---|---|---|---|
| Missing parts found, dev (checked) | 12/14 | 14/14 | 14/14 |
| **Missing parts found, held out** | **11/12** | 9/12 | 10/12 |
| False missing parts, dev / held out | 0 / 0 | 1 / 2 | 10 / 2 |
| Complete texts with a false missing part, dev / held out | 0/6 / 0/3 | 1/6 / 0/3 | 4/6 / 1/3 |
| Tone right, dev, model's label alone | 4/18 | 18/18 | 14/18 |
| Tone right with the check of R4, dev / held out | 17/18 / 10/12 | 18/18 / 12/12 | 14/18 / 9/12 |
| Intent proposed right, dev / held out | 16/18 / 11/12 | 16/18 / 11/12 | 7/18 / 4/12 |
| Grammar: errors found / false, of 10 + 10 | 10 / 1 | 9 / 0 | 7 / 0 |
| Model part for a 202-word email | 65 s | 92 s | 49 s |

All answers were readable as structured output (SC-005).

**Findings**
1. *Asking what is missing does not work; asking for a quote does.* On the same 18 texts, Qwen3.5 2B
   found 7/14 missing parts when asked to list them, and 12/14 (before checks) when asked to copy the
   words for every part. A quote can also be checked against the text.
2. Every prompt needs a worked example; without one, small models fill the fields with junk.
3. Tone must be its own request. Combined with the parts, the model repeated the example's tone.
4. Gemma 4 E2B calls almost everything "demanding" but quotes no offending words. Counting a
   mismatch only with a valid quote fixes this.
5. The 202-word email took 65 s with Gemma: intent 7, parts 17, tone 13, grammar 28. With `--intent`
   given it is 58 s. **SC-004 (60 s) is met only just, and not when the intent is proposed** (R5).

**Go/no-go**: go. Gemma 4 E2B, already the recommended model for this laptop, meets SC-003 on the
held-out texts. Qwen3.5 2B works but is weak at proposing intents: with it, `--intent` matters.

**Limits**: the samples are small (12 held-out texts, only 3 of them complete) and all written by one
author in clean English. The 40-text set (FR-037) has to confirm the numbers. The report check for
overlapping sections, the `email` and `reply` intents, and `contractions` were not tested.

### Evaluation set v1 with the real checks (T036–T038, 2026-12-16)

Gemma 4 E2B (Q4_K_M), same laptop, 42 texts (23 dev, 19 held out) and 20 grammar sentences.
*Baseline*: prompts of the spike (v1). *Text first*: text before task (R5), dev texts only.
*Final*: prompts v2, in the order of the spike, with worked examples for grammar.

| | Baseline | Text first (dev) | **Final** |
|---|---|---|---|
| Missing parts found, dev / held out | 14/16 / 16/16 | 14/16 | **14/16 / 16/16** |
| Complete texts with a false part, dev / held out | 2/10 / 1/6 | 1/10 | **1/10 / 1/6** |
| Tone right, dev / held out | 22/23 / 15/19 | 21/23 | **22/23 / 15/19** |
| Main message placed right, dev / held out | 19/20 / 14/17 | 20/22 | **19/20 / 14/17** |
| Intent proposed right, dev / held out | 20/23 / 16/19 | 13/23 | **20/23 / 16/19** |
| Grammar sentences: found / false, of 10 + 10 | 10 / 1 | not run | **10 / 1** |
| Wrong corrections in the texts, dev / held out | 4 / 5 | 4 | **4 / 4** |
| Usable answers | 180/180 | 95/95 | **180/180** |
| Median per text, dev | 39 s | 36 s | 39 s |
| 202-word email, intent proposed / given | 81 s / 76 s | not run | **67 s / 60 s** |

The last row was timed alone, twice per version (66.4 and 67.8 s; 60.0 and 60.2 s). The baseline is
slower than the 65 s of the spike; the cause was not looked into.

- **SC-003 met**: 30 of 32 missing parts (94 %); 2 of 16 complete texts with a false part (13 %).
- **SC-005 met**: 100 %.
- **SC-004**: missed the first target of 60 s when the intent is proposed (67 s). The maintainer
  accepted 67 s; the target is now 70 s.
- Weak points: tone on held-out texts is 79 %; three of the four mistakes call a polite text
  "demanding". Six of the 42 texts get a wrong grammar correction, some of them a changed tense.
  Held-out texts were not used for tuning.

### Final version, two models (T067, 2026-12-16)

Prompts v3 (the overlap request is new, the others are as in v2), same laptop, 4 threads. Prompts were
tuned with Gemma on the dev texts only.

| | Gemma 4 E2B | Qwen3.5 4B |
|---|---|---|
| Missing parts found, dev / held out | 14/16 / 16/16 | 16/16 / 14/16 |
| Complete texts with a false part, dev / held out | 1/10 / 1/6 | 2/10 / 1/6 |
| False missing parts in all texts, dev / held out | 1 / 1 | 2 / 4 |
| Tone right, dev / held out | 22/23 / 15/19 | 23/23 / 19/19 |
| Main message placed right, dev / held out | 19/20 / 14/17 | 20/22 / 16/17 |
| Intent proposed right, dev / held out | 20/23 / 16/19 | 19/23 / 15/19 |
| Grammar sentences: found / false, of 10 + 10 | 10 / 1 | 10 / 1 |
| Wrong corrections in the texts, dev / held out | 4 / 4 | 3 / 3 |
| Repeated sections: found / false, of 8 + 10 | 7 / 0 | 8 / 0 |
| Places with a wording (quality not rated here) | 27/30 | 28/30 |
| Usable answers | 230/230 | 230/230 |
| Median per text, dev / held out | 38 s / 36 s | 61 s / 57 s |
| 202-word email, intent proposed | 67 s | 89 s |

- Both meet SC-003 (Gemma 94 % found, 13 % false; Qwen 94 %, 19 %) and SC-005. Only Gemma meets SC-004.
- Gemma stays the recommended model for this laptop. Qwen judges tone better and is worth it for who
  can wait. In 4 of 8 reports, Gemma put the main message in its own words instead of copying
  it; core then drops it, and nothing is said about its place.
- Two of Gemma's four tone mistakes on held-out texts are polite requests in reports ("Please approve
  it by 1 December") called demanding.

## R1. Where the code lives

**Decision**: a `write` module in core with the text model, rules, prompts, checks and evaluation.
No new crate and no new dependency. Language data (word lists, patterns, reasons, intents) sits in
`write/en/`, behind one `LanguageRules` struct.

**Rationale**: constitution II and VI; the GUI (004) reuses it. A struct with data is enough for
ru/zh later (FR-006); no plugin interface.

**Alternatives considered**: a separate crate (nothing to isolate); LanguageTool (Java), Harper or
Vale (a large dependency with its own rule model; our reasons and profiles would sit on top of it).

## R2. Text model and rules

**Decision**: a hand-written splitter: blocks by blank lines, list markers, headings, `>` quotes and
code fences; then sentences at `.?!` with exceptions (abbreviations, initials, decimals, URLs). Words
are letter runs with inner apostrophes and hyphens. Syllables for Flesch–Kincaid by vowel groups with
the usual silent-e corrections. Rules are functions over this model that return findings; lists are
JSON files compiled in. No regex dependency: patterns are matched on words.

Passive: form of *be*, up to two adverbs, then a participle (`-ed` or a list of irregular ones), minus
a list of states ("is interested"). In the 18 dev texts it found the 5 passives with no false one.

**Rationale**: deterministic, fast, fixture-testable. `unicode-segmentation` would not handle the
exceptions that matter (abbreviations, line-based text).

## R3. Spelling

**Decision**: use enabled dictionaries with English as both source and target (`wikt-en-en`). A word
is reported when
- a built-in list of common misspellings has it (about 150, with the correction), or
- every sense of its lowercase headwords is marked as a misspelling (the correction is taken from
  the gloss), and it is not a regular form of another word, or
- it is unknown: not found at all, written in lowercase, not in the user's own words.

Capitalized unknown words are taken as names and not reported. `'s` is removed before the lookup.

**Rationale**: "is it in the dictionary?" fails, because Wiktionary lists `recieve`, `teh` and
`thier` as headwords. The rule caught 13 of 20 common misspellings; the rest (`seperate`, `untill`,
`alot`, `writting`…) have other rare senses, hence the built-in list. In 513 words of correct text it
flagged only two names and a possessive, all covered by the last paragraph. Flagging a word with
*any* misspelling sense finds more (18 of 20) but also flags `to`, `there` and `team`. The bilingual
`wikt-ru-en` lacks forms such as `is`, `was` and `reports` and cannot be used.

**Alternatives considered**: Hunspell dictionaries (one more data format and download); no spelling.

## R4. Model requests and checks

**Decision**: up to four kinds of request, each with a grammar (and the same JSON Schema for Ollama)
and worked examples, at temperature 0:

| Request | Design | Checks in core |
|---|---|---|
| intent | one name from the list | — |
| parts | for each part the exact words, or `""`; plus the main message | quote must be in the text; else missing |
| tone | offending words first, then tone and reason; one fitting and one bad example | a mismatch counts only with a quote that is in the text |
| overlap | reports with two or more own sections: the two most similar sentences of different sections, then whether they say the same | both quotes must be in the text, in different sections; not a summary; not when both have figures and none is the same |
| grammar | five numbered sentences per request; corrected sentence | dropped when unchanged, when only punctuation differs, or when more than a third of the words change |

Further checks per part: `by_when`, `when` and `return_date` need a digit, weekday or word such as
"tomorrow"; `evidence` needs a digit; `what` of a request needs an asking form in the quoted
*sentence*; `contact` does not count when it is only the signature (added after the
held-out run, where both better models made this mistake; not in the figures of S1).

The reason and key language for a missing part come from core, not from the model: they are the same
every time, reviewed, and cost no generation time. A main message that cannot be found in the text
gives no statement about its place. One unreadable answer is retried once; then that request is
listed in `skipped`, the others still count.

Text goes between markers, and the system message says it is data. The model can only fill fields
with quotes from the text, so instructions hidden in a text cannot produce other output.

**Rationale**: S1. This replaces the single analysis prompt with an open `missing_parts` list that
the design inputs (§6) suggested.

**Overlapping sections** (T064, was open): kept. On 18 reports, 8 with two sections that repeat
each other in other words and 10 without:

| | dev (4 + 4): found / false | held out (4 + 6): found / false |
|---|---|---|
| Word overlap of two sentences, no model (tuned on dev) | 3 / 0 | 3 / 4 |
| Gemma 4 E2B, "name a repetition, or nothing" | 3 / 4 | not run |
| **Gemma 4 E2B, the most similar pair, then "same?"** | **4 / 0** | **3 / 0** |
| Qwen3.5 4B, the same prompt | 4 / 0 | 4 / 0 |

Asked for a repetition, the model names one in every report, as it did with tone. Asked for the most
similar pair first, it judges well: no false finding, where up to 20 % were allowed. A word list
cannot tell "north team, 820 calls" from "south team, 640 calls". These are short, clean reports by
the author of the prompt; long ones were not tested. The rule against different figures was added after
this test.

**Order of the fields with Ollama** (found with a real one, 2026-12-16): Ollama makes the model fill the
fields in the order of the schema's `properties`, and `serde_json` sorts them by name. The model then said
"same" before it had copied the second sentence, and gave the tone reason before the words. The engine
now sends the fields in the order of `required`. With `dolphin3:8b` this turned a wrong "no" into "yes".
The explanations of 002 are sent in their intended order too. The local engine uses its own grammar and
was never affected.

## R5. Speed

**Decision**: show results as they arrive (rules at once, parts after about 20 s, then tone, then
grammar). The engine keeps the common beginning of consecutive prompts, in whole batches, so the
tokens generated are the same as without it (checked with Gemma, `crates/llama/tests/reuse.rs`).
The prompts keep the order of S1: task and examples first, text last.

**Rationale**: with the text first, the time to the first token fell from about 9 to 4.5 s per request,
but the whole check only got 10 % faster, and the intent proposals fell from 20/23 to 13/23. So the
order was not changed. In the order of S1 the reuse only helps between grammar requests. Worked
examples for grammar brought more: the model repeats fewer correct sentences.

**Alternatives considered**: skipping grammar by default (an option loses the most reliable check);
a smaller model (2B: more false findings).

## R6. Dismissed findings without stored text

**Decision**: a dismissal is stored as SHA-256 over a random per-installation key, the category, the
rule, the sentence (lowercase, single spaces) and the marked words. The key comes from SQLite's
`randomblob(32)`, so core needs no random-number dependency. Whole-text findings use an empty
sentence and the first 200 characters of the text. The rule is part of it because several whole-text
findings share a category ("no greeting", "no closing"). When a review is saved, dismissed findings
get a second mark if their sentence changed after the dismissal.

**Rationale**: FR-028 and FR-031: survives edits elsewhere, cannot be read back, and equal sentences
on two machines give different marks. Someone who has the database can still test a guess; this is
documented. Editing the sentence brings the finding back, which is wanted.

Dismissals apply in the CLI (later the GUI), not in the API or MCP: the server does not know whose
text it is. The user's own words apply everywhere on that machine.

## R7. Wordings

**Decision**: one request per finding: problem, reader, sentence, two worked examples; 1–3 strings. The
place is widened to whole sentences. Dropped: equal to the original, not ending like a sentence, or
containing a digit, month, weekday or other time word that is not in the sentence, or a name that is
not in the text (placeholders in brackets are allowed). Invented facts in small letters ("two
weeks") are not noticed. Suggestions of rules (a simpler word)
need no model.

**Rationale**: the first version without examples gave junk (`": "`) in 5 of 8 cases with Gemma; with
examples and a grammar that demands a capital letter and an end mark, no answer was junk and none had
an invented figure. Gemma and Qwen3.5 4B gave usable wordings for all 8; Qwen3.5 2B did not ("New
system for order management is in progress"). These are the author's impressions; the maintainer's
rating (SC-006) decides.

**Measured (T043, 2026-12-16)**: 30 cases with the real reasons of core, Gemma 4 E2B: every case got one
or two wordings, 7–16 s each, none with an invented date or figure. One invented a place ("in the
building"), which the checks cannot see. Weak are words that are not precise ("a lot", "soon", "some
documents"): the model paraphrases instead of leaving a placeholder. A third worked example for them
was tried and dropped: it did not help on `dev` and changed the meaning of another case. **SC-006 met**:
the maintainer rated 27 of 30 (90 %) as better with the same meaning (2026-12-16). The three others are
all words that are not precise: "some documents", "soon", "a lot". For these findings only wordings
with a placeholder are shown since then; otherwise the tool says it has no better wording.

## R8. Backend, server and MCP

**Decision**: `Backend` gets `write_analyze` and `write_wordings`. Rules are a plain core function
that never goes through a backend: the CLI runs them locally, the server in a blocking task without
the generation permit (FR-035). One analysis is one job of the server's worker, also when it makes
several requests; cancellation works between and inside them. `StreamEvent` gets `Findings`.

**Rationale**: 003's pattern; additive (constitution IV). `Operation` already reads unknown names.

## R9. Review in the terminal

**Decision**: line-based questions with the standard library, on a working copy. Every place is
its own question. After a change the rules run again on the whole text (instant, and right for rules
that compare places, such as mixed dates); findings already decided do not come back, findings of the
model are moved, or dropped when the change touches them. Saving writes a temporary file
next to the target and renames it, after comparing a hash of the file with the one read. When that fails, the review asks for another
file, so the decisions are not lost.

**Rationale**: no terminal-UI dependency for a feature whose real home is the GUI (004).

## R10. Evaluation

**Decision**: `eval_write_v1.json`: at least 40 texts (the 30 of S1 plus new ones for `email`,
`reply` and reports), the grammar sentences and 30 findings for wordings. Each text is marked `dev`
or `held_out`, and the report shows the two separately. It also holds expected rule findings
(SC-002), which a normal CI test checks without a model. `eval --only write` uses 007's report and
compare code; the kind is stored in the summary.

**Rationale**: FR-037, constitution V. Separating the sets keeps the numbers honest after tuning.
