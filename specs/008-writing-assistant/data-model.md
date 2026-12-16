# Data Model: Writing Assistant

Wire shapes: [contracts/http-api.md](contracts/http-api.md). Decisions: [research.md](research.md).

## 1. Input

**CheckRequest**: `text`, `intent?`, `audience?`, `profile?`, `indirect`, `parts` (rules, model),
`model?`. Lives only while the check runs (FR-031).

**Document** (internal, built once per check): the text with byte spans for blocks, sentences and
words.

| Block kind | Checked as |
|---|---|
| `subject` | first line `Subject: …`; only subject rules |
| `greeting`, `closing`, `signature` | presence only |
| `paragraph` | all sentence and word rules |
| `heading`, `list_item` | word rules; list items also parallelism; never joined with neighbors |
| `quoted`, `code` | skipped, not counted |

Inside blocks, links, email addresses and paths are opaque words. Spans are UTF-8 byte ranges in
core and converted to character positions at the edge (API, JSON).

## 2. Findings

**Finding**

| Field | Rules |
|---|---|
| `id` | `r1…` for rules, `m1…` for the model; unique in one result |
| `category`, `rule` | below; `rule` is the stable name of the check |
| `origin` | `rule` \| `model` |
| `priority` | `high` (missing part, tone, spelling, grammar), `normal`, `low` (contractions) |
| `places` | character ranges with `quote`; empty = whole text; `text[start..end] == quote` always |
| `reason` | one or two plain sentences; built in core, also for most model findings (R4) |
| `suggestions` | 0–3 replacements for the place, or phrases to add when there is no place |
| `hidden` | only in CLI results with `--show-hidden` |

| Category | Origin | Rules |
|---|---|---|
| `long_sentence` | rule | sentence words above the limit; paragraph sentences above the limit |
| `hard_to_read` | rule | words above the hard limit, ≥ 3 clauses in more than 20 words, or at least 15 words and a grade above the limit by 6 |
| `simpler_word` | rule | word and phrase list |
| `filler` | rule | filler list; `-ly` adverbs minus the exception list |
| `passive` | rule | form of *be* + up to two adverbs + participle, minus the state list |
| `harsh` | rule | email profile only: must, should, demand, require, "I want" |
| `vague` | rule | relevant, significant, soon, ASAP, some… |
| `spelling` | rule | R3 |
| `mechanics` | rule | lowercase start; `!` (email profile only); ALL CAPS |
| `consistency` | rule | mixed date formats, mixed number formats, two spellings of a term, abbreviation not introduced |
| `parallelism` | rule | list items that start with different word forms |
| `redundant` | rule | "sum of", "total" with a sum; the same opening words in every list item |
| `structure` | rule | email profile: subject missing, empty or over 50 characters; greeting; closing; body length |
| `missing_part` | model | one `rule` per part name (§3) |
| `main_message` | model | `late` |
| `tone` | model | `demanding`, `blaming`, `too_casual`, `too_formal`, `contractions` |
| `grammar` | model | `sentence` with one corrected sentence |
| `report` | model | `overlap`: two places, one in each section; not for summaries, nor when both sentences have figures and none is the same |

Order: rule findings by place, whole-text findings last; then model findings in the order of the
requests (parts, main message, tone, repeated sections, grammar), so that numbers stay the same while they arrive.
Overlaps (FR-012): `hard_to_read` replaces `long_sentence` on the same sentence; for word
categories, the longest match wins, then table order. A repeated unknown word or a mixed format is
one finding with several places.

**Summary**: `sentences`, `words`, `grade` (Flesch–Kincaid over the text), `reading_secs`
(words ÷ 200 per minute), `by_category`, `off`, `skipped`, `hidden` (CLI).

**CheckResult**: profile, intent, `intent_proposed`, audience, summary, findings, `main_message?`,
`tone?`, `model?` (id, reason, notes, ms, error).

## 3. Intents

| Intent | Parts checked by the model | Profile |
|---|---|---|
| `email` | `action` (what the reader should do, or that nothing is needed) | email |
| `request` | `what`, `who`, `by_when`, `thanks` | email |
| `introduction` | `who_writes`, `who_introduced`, `why`, `next_step` | email |
| `announcement` | `what`, `when`, `where`, `contact` | email |
| `apology` | `what_happened`, `apology`, `fix` | email |
| `reply` | `answer`, `next_step` | email |
| `out_of_office` | `reason`, `return_date`, `contact` | email |
| `report` | `goal`, `evidence`, `next_steps` | document |

Each part has, in core: a description for the prompt, the reason shown when it is missing, and key
language (0–3 phrases with placeholders) from design inputs §4.

**Audience**: `co_worker`, `manager`, `external`, `general`; each has one line of expectations for
the prompt (design inputs §5).

## 4. Profiles and settings

`Profile { sentence_words, hard_words, paragraph_sentences, body_sentences, grade }`; keys, ranges
and defaults in [contracts/cli.md](contracts/cli.md#settings). `write.off` holds category names;
unknown names are a configuration error.

## 5. Stored data: `user.db` migration 4

| Table | Columns | Notes |
|---|---|---|
| `write_words` | `word TEXT PRIMARY KEY`, `added_at TEXT` | own words, normalized; readable and editable by the user |
| `write_dismissed` | `mark BLOB PRIMARY KEY`, `added_at TEXT` | 32 bytes (R6); nothing else |
| `write_key` | `id INTEGER PRIMARY KEY CHECK (id = 1)`, `key BLOB` | 32 random bytes, made on first use |

Finding states in a review: open → accepted | edited | dismissed | skipped. Accepted and edited
change the working copy; dismissed writes a mark at once; nothing is written to the file before the
final confirmation.

## 6. Model requests

| Request | Output (constrained) | When |
|---|---|---|
| intent | one intent name | no `--intent` |
| parts | one quoted string per part, main message | always |
| tone | offending words, tone, reason | always |
| grammar | list of `{n, corrected}` for a batch of numbered sentences | always |
| wordings | 1–3 strings | on request |

Validation in core is in R4. Prompts carry `WRITE_PROMPT_VERSION`, separate from 002's version.
