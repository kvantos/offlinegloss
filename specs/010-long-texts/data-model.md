# Data Model: Long Texts

Additions to [008's data model](../008-writing-assistant/data-model.md). Wire shapes:
[contracts/http-api.md](contracts/http-api.md). Decisions: [research.md](research.md). Nothing here
is stored (FR-029).

## 1. Limits

| Name | Value | Meaning |
|---|---|---|
| `MAX_CHARS` | 100,000 | instant rules (unchanged) |
| `SINGLE_REQUEST_CHARS` | 10,000 | up to this, the model part is the 008 path (was `MAX_MODEL_CHARS`) |
| `MAX_LONG_CHARS` | 30,000 | model part, whole text or chosen sections together (FR-001, FR-017) |
| `TONE_PART_CHARS` | 2,000 | largest tone part (R5) |
| `FRAME_END_CHARS` | 1,500 | sections from the end in the frame (R3) |
| `OPENING_CHARS` | 2,000 | text for the intent request in the long path |
| `PAIRS` / `PAIR_MIN` / `PAIR_SURE` | 6 / 0.25 / 0.5 | pairs asked, smallest similarity asked, similarity at which unplaced quotes still count (R4) |
| `PAIR_FIGURES` | 3 | shared figures from which a pair is asked and its unplaced quotes count, whatever the similarity (F2) |

Characters are Unicode code points, as everywhere in 008.

## 2. Sections and parts

**Section** (from `Document::sections()`, numbered for people)

| Field | Rules |
|---|---|
| `number` | 1… in text order; the text before the first heading is number 0 and only exists when it has words |
| `heading` | the heading line without `#`; empty for number 0 |
| `start`, `end` | character positions in the whole text; `end` is the start of the next section |
| `chars` | `end − start` |
| `summary` | the heading is one of 008's summary headings (Conclusion, Summary, …); such sections are not compared in pairs |

A heading followed directly by another heading belongs to the next section. Sections are the same
for `write sections`, `--section` and the check, so numbers match.

**SectionChoice** (`--section`, API `sections`): a list of numbers or headings. A heading matches
when its words are the same, ignoring case and punctuation. No match, or a heading that matches
twice: error `invalid_input` with the section list; nothing runs (US3.5). Duplicates are ignored.
The chosen sections together must have at most `MAX_LONG_CHARS`.

**Part** (internal): what one request reads.

| Field | Rules |
|---|---|
| `spans` | one or more byte ranges of the whole text, in order |
| `sections` | the section numbers it touches |
| `kind` | `whole` (008 path), `frame`, `opening`, `tone`, `pair`, `grammar` |

Tone parts: whole sections in order while the sum is ≤ `TONE_PART_CHARS`; a longer section is
divided between paragraphs, a longer paragraph between sentences (FR-002). The frame: section 0
and section 1 (or the first section with words), then whole sections from the end, newest first,
while they fit in `FRAME_END_CHARS`; never the same section twice. Before a request is sent, its
prompt tokens plus `max_tokens` must be below `n_ctx` (R6); a part sized for the context that
still does not fit fails with `ContextFull` (§7), anything else that does not fit (a pair of long
sections) is listed in `not_read` with `too_long`. *Changed during implementation*: a tone part is
not divided further at that point; parts of 2,000 characters fit 2,048 tokens with room to spare,
and a part the model's own count finds too long is listed in `not_read` with `too_long` instead of
ending the check.

**Pair** (internal): two own sections (not `summary`, not number 0), their similarity (Jaccard of
their lower-case word sets without stop words, 0–1). The `PAIRS` most similar with similarity ≥
`PAIR_MIN` are asked; ties by text order.

**Finding** gains `section` (optional): the number of the section of its first place, set for
model findings of tone and grammar when the text has more than one part. Absent otherwise, so 008
results do not change.

## 3. Choosing checks

**CheckRequest** gains (both optional; without them the request means what it meant in 008):

| Field | Rules |
|---|---|
| `only` | list of categories (names of 008); unknown names: `invalid_input` naming the known ones. When given, the run's `off` list is every other category; `write.off` is not used for this run |
| `sections` | SectionChoice, above |

Each model request is needed by the categories in R9; a request runs only when a category that
needs it is chosen and not off, the model part is on, and (pairs) the intent is `report` with at
least two own sections. `missing_part` and `main_message` do not run with `sections` (FR-017).

## 4. Coverage

`Summary` gains three fields; `skipped` of 008 stays as it is.

| Field | Rules |
|---|---|
| `not_run` | `[{check, reason}]`: chosen checks that did not run: `needs_ai` (model check without the model part), `whole_text` (with chosen sections), `not_report` (pairs for another intent), `cancelled` |
| `sections` | the sections read: `[{number, heading, start, end}]`; only when the text has more than one part or sections were chosen |
| `not_read` | `[{number, heading, check, reason}]`: sections a check could not read: `unreadable` (no readable answer twice), `cancelled`, `too_long` |

FR-006: when the frame has no readable answer, no `missing_part` is reported and `not_run` names
`missing_part` with reason `unreadable`. The CLI prints all three in the summary lines (FR-018).

## 5. Progress

**Step** of `analyze` gains:

| Step | Sent | Carries |
|---|---|---|
| `Plan` | once, after the intent (or before the first request when the intent is given) | `requests`, `parts` (tone parts), `estimate_secs`, `checks` (the request kinds that will run) |
| `Progress` | after every request | `done`, `requests`, `check`, `section` (number of the part's first section, if any), `remaining_secs` |

`remaining_secs` = remaining planned requests × their figures from R1 × (real ÷ estimated time of
the requests done). The first estimate uses the figures alone.

Over the API these are the stream events `plan` and `progress` (old clients ignore unknown events,
003 rule). Non-streamed answers do not carry them.

## 6. Server

**JobRequest** gains:

| Kind | Runs | Permit |
|---|---|---|
| `WriteModel { model? }` | choose and load the write model; returns `ModelInfo` and the choice (reason, notes) | normal wait (`busy` after `queue_wait`) |
| `Generate { model_id, request }` | one generation with that model (loads it again if another model was loaded meanwhile) | waits without limit; marked as a check request |

`JobRequest::Analyze` stays for the local backend path and old code; the server's check no longer
uses it. **Busy rule**: a request gets `busy` only when `queue_wait` passed and the permit is held
by a job that is not a check request (R8).

**ServerInfo** gains `features: [string]`: `write_long`, `write_only`, `write_sections`. Missing
means a server before 010 (R11).

## 7. Errors

No new error code; the existing ones of 003 carry them.

| Case | LlmError | API code |
|---|---|---|
| text or chosen sections over 30,000 characters with the model part | `Core(InvalidInput)` (as for 10,000 today) | `invalid_input` |
| a prompt that does not fit the context (own engine; Ollama HTTP 400 about the context) | new `ContextFull { tokens, n_ctx }` | `invalid_input`, "the text is too long for the model's context (N of M tokens)" |
| an answer stopped by the end of the context (own engine; Ollama `done_reason: "length"` before `num_predict`) | new `AnswerCut` | `internal` |
| Ollama counted far fewer prompt tokens than sent (R7.5) | `EngineUnavailable` | `engine_unavailable`, "Ollama on the server is too old for long texts; update it" |

Inside a check, a request that ends with `AnswerCut` counts as unreadable for its part (`not_read`),
and the check goes on; `ContextFull` there means the sizing is wrong and ends the check with the
error. Translation and explanation return both errors as they are (FR-026).
