# Research: Long Texts

Decisions for [plan.md](plan.md). Each: decision, rationale, alternatives. Measured on the reference
laptop (16 GB, no GPU, 4 threads) with Gemma 4 E2B (Q4_K_M), the project's own engine at context
4,096, temperature 0, on 2026-12-18. The harness ran `write::analyze::analyze` of 008 unchanged on
texts and pieces of texts prepared outside the product; nothing of it is part of the code.

## M1. Material

Ten synthetic reports written for this research, in two versions each:

| Text | Characters | Made of |
|---|---|---|
| L1 | 4,105 / 4,107 | a support team's yearly report |
| L2 | 7,624 / 7,611 | an office move |
| L3 | 12,866 / 12,999 | annual report: L1 and four department chapters |
| L4 | 19,996 / 20,111 | L2 and six chapters |
| L5 | 23,797 / 24,033 | all chapters (53 sections) |

**A** is complete: a goal and the main message in the introduction, next steps at the end. **B**
has no goal and no next steps, the main message only in the closing summary, one to three sentences
with a harsh tone (one per source report), and one to three sections that repeat an earlier section
in other words, far apart. Like the texts of 008, they are written by one author in clean English;
the samples are small. They are the seed of the long evaluation texts (FR-028), not the whole of it.

## R1. Time per check (FR-020, SC-001, SC-005)

Seconds per request, and per 1,000 characters of text, from 280 requests:

| Request | Size of its text | Seconds | Per 1,000 characters of the whole text |
|---|---|---|---|
| Intent | first part, ≤ 4,000 characters | 19–21 | — |
| Parts and main message, whole text (008) | 4,000–7,600 | 44–62 | 8–11 |
| Tone, whole text (008) | 4,000–7,600 | 27–45 | 6–7 |
| Overlap, whole text (008) | 4,000–7,600 | 34–49 | 6–9 |
| Grammar, 5 sentences | — | 12.8 average | **33–36** |
| Tone per part of ≤ 2,000 characters | ~1,700 average | 16 | 9.6 |
| Tone per part of ≤ 4,000 / ≤ 8,000 | ~3,400 / ~6,700 | 24 / 41 | 7.0 / 6.2 |
| Parts per part of ≤ 4,000 | ~3,400 | 35 | 10–11 |
| Frame (R3) | 1,400–2,100 | 21–38 | — |
| One pair of sections (R4) | two sections | 14–15 | — |

A tone request takes about **10 s + 4.5 s per 1,000 characters** of its part (within 2 s for all
three sizes). Grammar is almost all of the time and grows with the number of sentences, not with
the parts.

The full check of 008 per part (intent, then parts, tone and grammar for each part of ≤ 4,000
characters) took 704 s for 12,999 characters, 1,001 s for 20,111 and 1,255 s for 24,033: about
**52 s per 1,000 characters**.

**Decision**: with the design below, a report of 30,000 characters needs about 25 minutes: grammar
~84 requests (~18 min), tone ~16 parts (~5 min), intent, frame and 6 pairs (~2 min). SC-001 (35 min)
holds with room. The estimate (FR-020) is the sum over the planned requests with the figures above,
kept in one table in core; after each finished request the rest is scaled by the ratio of real to
estimated time so far. On the reference laptop the first estimate is already within 40 % (SC-005).

**Alternatives**: a fixed seconds-per-character rule (wrong as soon as checks are left out, because
grammar dominates); storing the speed of the last run per model (more state for little gain; can
come later if the first estimate is far off on other machines).

## R2. Dividing reports under 10,000 characters (FR-005, FR-012, SC-006)

L1 and L2 (A and B) read whole as in 008, and divided into parts of ≤ 2,000 characters with parts
and tone asked per part, a part counting as present when any part has it:

| | Whole (008) | Divided (≤ 2,000) |
|---|---|---|
| Planted missing parts reported, of 4 | 3 | 1 |
| Harsh-tone sentences found, of 2 | 0 | 1 |
| Repeated sections found, of 2 (overlap, whole text) | 0 | not asked |
| False findings in the complete texts | 1 (L2A main message "late") | 0 |
| Seconds for parts and tone | 71–106 | 115–213 |

Dividing loses missing parts, because some part always offers a sentence the model calls a goal or
a next step (R3), and it takes 50–100 % more time.

**Decision**: texts that fit one request (up to 10,000 characters) are checked exactly as in 008.
The gate of SC-006 (10 points more found, at most 25 % more time) is not met.

**Alternatives**: dividing only the tone (1 of 2 more found, but n = 2 and +60 % tone time: not
enough evidence; the evaluation can test it later).

## R3. Missing parts and the main message in a long text (FR-006, FR-009)

Three ways, on the long texts:

1. **Union over parts** (FR-006 as written: a part is present if any part has it): the parts
   request per part of ≤ 4,000 characters. Of the 6 planted missing parts in L3B–L5B, **1** was
   reported. Every report has *some* sentence that a small model accepts as a goal ("The most
   important lesson is…") or a next step (a harsh demand in the middle). The checks of 008 accept
   them, because the words are really in the text. Main message: 3–9 different answers, one per
   part, and no rule to choose one.
2. **First part only**: misses next steps and a closing main message by construction.
3. **Frame**: one parts request on the opening and the ending of the text: the first section (with
   the text before the first heading), and then the last sections, as many as fit in 1,500
   characters. Frames were 1,400–2,100 characters.

| Frame, 10 texts | Result |
|---|---|
| Missing parts reported, B texts | 7 of 10 (both in L1B and L2B; next steps in L3B–L5B; the goal in L3B–L5B was taken from "The report has one chapter for each department.") |
| Parts reported missing although present, A texts | **0 of 15** |
| Main message: the planted sentence | 9 of 10 (in L2A, a sentence from "Lessons learned"; 008 also errs on L2A) |
| Main message "late" when it is late (B) | 5 of 5 |
| Time | 21–38 s, one request |

The frame matches 008 on the short texts (whole L1B/L2B: 3 of 4 missing parts; frame: 4 of 4) and
does not get worse with length: L3–L5 give the same answers, because the frame is the same size.

**Decision**: for a text over 10,000 characters, one **frame** request answers goal, next steps and
the main message. "Early" is decided in the whole text with the rule of 008. **Evidence** (reports
only) is present when the frame quotes it or, without a model, when any section outside the frame
has a sentence with a figure, the same test 008 applies to the quote. When the frame request has no
readable answer, no part is reported missing and the summary says it could not be decided (FR-006).

**Spec change (FR-006, applied)**: "missing only when it is in no section" becomes "missing only when
it is not where readers look for it: goal and main message in the opening, next steps in the ending;
evidence anywhere". The intent of FR-006 (a goal in the introduction is not missing because the
other sections lack it) is kept; the union is what research rejects.

**Alternatives**: union over parts (rejected above); a frame of 4,000 characters per side (more
time, more candidate "goals"); asking for parts per section and then a second request to choose
(twice the cost and the same false "present" answers as input).

## R4. Repeated sections far apart (FR-008, SC-004)

Ranking the pairs of own sections (summaries left out, as in 008) by word overlap, without a model:
Jaccard similarity of their word sets without stop words. Then the overlap request of 008 on each
pair alone: `# Report`, the two headings and their bodies.

| | L1B | L2B | L5A | L5B |
|---|---|---|---|---|
| Pairs | 15 | 55 | ~1,300 (top 12 asked) | ~1,300 (top 12 asked) |
| Rank of the planted pairs | 1 | 1 | — | 1, 2, 3 |
| Similarity of planted / highest other | 0.59 / 0.34 | 0.81 / 0.39 | — / 0.41 | 0.60–0.81 / 0.41 |
| Model said "same" for the planted pair | yes | yes | — | yes, yes, yes |
| Reported after the checks of 008 | 1 of 1 | 0 of 1 | — | 2 of 3 |
| False pairs reported | 0 | 0 | 0 | 0 |
| Seconds per pair | 13.6 | 14.8 | 14.0 | 15.1 |

The model answers "same" too often (20 of 89 other pairs), but nearly always by quoting one
sentence twice; the 008 check (two places in two different sections, no conflicting figures)
removes all of them. The two planted pairs it lost were rewritten quotes ("The IT partner began…"
for "Our IT partner began…"), so their places could not be found.

The whole-text overlap request of 008 found 0 of 2 planted pairs in L1B and L2B.

**Decision**: over 10,000 characters, ask the overlap request for the **6 most similar pairs** with
similarity ≥ 0.25 (at most 90 s). A "same" answer whose quotes cannot be placed still counts when
the pair's similarity is ≥ 0.5; then the places are the two headings. With these rules all 5
planted pairs and none of the others would have been reported. Within chosen sections (US3) the
same ranking runs among them. Up to 10,000 characters, 008's single request stays (R2).

**Alternatives**: all pairs (about 1,300 for the 51 own sections of L5, over 5 hours); comparing each section with
a summary of the others (a summary request per section, and small models summarize badly); word
overlap alone without the model (would work on these texts, but repeats in other words are what the
model is for, and one threshold tuned on 5 pairs would be overfitted).

## R5. Tone in a long text (FR-007)

No size found the harsh sentences reliably: 1 of 9 over all runs (whole texts 0 of 2; parts of
≤ 2,000 characters 1 of 4; ≤ 4,000 and ≤ 8,000 0 of 7), with no false tone finding. The tone request
of 008 judges the overall tone, and one harsh sentence in a factual section does not change it. The
instant rule `harsh` (008) is the check for single phrases; the planted sentences were outside its
word list.

**Decision**: tone is asked per part of **at most 2,000 characters made of whole sections**
(sections over 2,000 are divided between paragraphs). A tone finding names the section of its quote.
This is the smallest size measured and costs about 5 minutes for 30,000 characters. A literal
request per section would mean 53 requests for L5 (~9 minutes) for sections of 450 characters on
average. Improving the detection of single harsh sentences belongs to the prompts of 008 and its
evaluation, not to dividing.

**Spec change (FR-007, applied)**: "Tone MUST be judged per section" becomes "per part of at most
2,000 characters made of whole sections; a mismatch names the section of its quote".

## R6. Dividing the text (FR-002, FR-004)

**Decision**: sections come from `Document::sections()` of 008 (every heading starts one; the text
before the first heading is section 0). A heading directly followed by another heading joins the
next section. Parts are made of whole sections in order up to the size of the request (R5: 2,000
characters for tone); a longer section is divided between paragraphs, and a paragraph longer than
that between sentences. Every request carries the positions of its text in the whole text, and every
answer is checked against the whole text, so findings carry their places in it (FR-004). Grammar is
unchanged: 5 sentences per request over the whole text (or the chosen sections).

Before a request is sent, its prompt and answer must fit the model's context: the engine's
`count_tokens` plus `max_tokens` must be below `n_ctx`. A part that does not fit is divided further;
a sentence that does not fit fails with an error, never with a shortened request. With 4,096 tokens
(desktop) and 2,048 (phone) all parts of R5 and the frame fit.

## R7. Nothing cut silently: Ollama (FR-026, SC-009)

Ollama 0.40.17 on the reference laptop, `gemma4:e2b`:

| Case | Result |
|---|---|
| 24,033 characters (6,120 tokens), `num_ctx` 4,096 | HTTP 400 "the prompt is longer than the context length…" |
| Same, `truncate: false` (with or without `shift: false`) | HTTP 400 "request (6120 tokens) exceeds the available context size (4096 tokens)" |
| Same, no `num_ctx` | HTTP 400 (the server default context is 4,096 here) |
| 3,852-token prompt, `num_ctx` 4,096, `num_predict` 600 | stops after 244 tokens, `done_reason: "length"` |

This version refuses instead of cutting the prompt, and stops an answer at the end of the context
instead of moving the window. Older versions cut the prompt's start silently. English reports took
3.9 characters per token.

**Decision**:
1. Send `num_ctx` always, equal to `model.context` or the device class default (4,096), and use it
   as `ModelInfo::n_ctx` of the Ollama engine (today 0), so parts are sized as for the own engine.
2. Send `truncate: false` too (accepted by 0.40.17; ignored by versions that do not know it).
3. Map HTTP 400 with "context" in the message to the error "the text is too long for the model's
   context" (`invalid_input`), as the own engine will (data-model.md §7).
4. An answer that ends with `done_reason: "length"` before `num_predict` tokens is cut by the context:
   an error, not an unreadable answer.
5. `prompt_eval_count` below half of the estimated tokens of the prompt means an older Ollama cut
   it: an error naming the Ollama version as too old.

Translation, explanation and wordings go through the same engine, so FR-026 holds for all of them.
The own engine already refuses prompts over its context (`llama/src/engine.rs`); it gets the same
check for answers cut by the context (today `max_tokens` is silently lowered to what is left).

**Alternatives**: estimating tokens and trusting them (estimates are 3–30 % off depending on the
text); a larger `num_ctx` for long texts (more memory, against FR-027, and not needed once parts
are sized).

## R8. Letting others in on the server (FR-023, FR-024, SC-008)

Today a writing check is one worker job: it holds the single permit for all its requests, and other
requests get `busy` after `queue_wait` (10 s).

**Decision**: on the server the check no longer runs inside the worker. `ops::WriteCheck` runs
`analyze` on a blocking thread with a **queued engine**: an `LlmEngine` whose `generate` submits one
`JobRequest::Generate` to the worker and waits for it. The worker runs it with the backend's loaded
write model. The permit is handed over in arrival order (tokio's semaphore is fair), so a request
that arrives during a check runs after the check's current request, and the check's next request
waits behind it (SC-008). The check's own requests wait without the `busy` limit. Another request
gets `busy` only when the permit is held past `queue_wait` by something that is not a check request;
while a check request holds it, the wait goes on, because it is next. Leaving cancels the running
request and stops the check before its next one (FR-024). Before the first request one
`JobRequest::WriteModel` job chooses and loads the model and returns its `ModelInfo` and choice. If
another request loads a different model in between, the next check request loads the write model
again; that costs load time, not correctness, and is shown as a note.

The CLI without a server keeps calling `analyze` directly; nobody else uses its engine.

**Alternatives**: a state machine in core that the worker steps through (the same effect with much
more code in core and both backends); running waiting jobs inside the check's job between requests
(nested jobs, unclear when a second long check arrives); a second worker thread (two models in
memory).

## R9. Choosing what runs (FR-013–FR-018)

**Decision**: one list, the existing category names of 008 (`spelling`, `grammar`, `tone`, …). The
CLI gets `--only <c,…>` and the API and MCP an `only` list; without it, everything runs as in 008.
The chosen list replaces `write.off` for this run. The model runs only with `--ai` / `parts` with
`model` / `ai: true`, as in 008 (FR-014). Each model request is tied to the categories that need it:

| Request | Needed by |
|---|---|
| Intent (when not given) | missing_part, main_message, tone, report |
| Parts or frame | missing_part, main_message |
| Tone | tone |
| Overlap and pairs | report (intent `report`, more than one section) |
| Grammar | grammar |

So `--only spelling,grammar --ai` asks only grammar (FR-015, SC-007). A chosen model category
without `--ai` is named in the summary as not run, with how to switch it on (US2.3). Unknown names
list the known ones and nothing runs (US2.5).

**Sections (FR-016, FR-017)**: `write sections` lists number, heading and length, without a model.
`--section <N|heading>` (repeatable) and `sections` in the API choose them; headings are compared
like the summary headings of 008 (case and punctuation ignored). The limit of 30,000 applies to the
chosen sections together; missing parts and the main message do not run and are named. The intent,
when not given, is proposed from the opening of the whole text (it says what the text is), not
from the chosen sections.

## R10. Wordings and review in long texts (FR-019)

Wordings of 008 send the whole text as context. **Decision**: for texts over 10,000 characters, the
context is the section that holds the finding (with its heading), divided like a part when it is
longer than 2,000 characters. `write review` passes `--only` and `--section` to its check, and asks
wordings with the same rule.

## R11. Old servers (FR-025, SC-010)

**Decision**: `info` gains `features: ["write_long", "write_only", "write_sections"]`. The remote
client reads it once; against a server without them, a text over 10,000 characters, `--only` or
`--section` with `--ai` keeps the instant findings and says "the server is older than this client;
update it to check long texts, choose checks or sections". Unknown fields are already ignored by v1
servers, so nothing breaks; the client just does not rely on them. Old clients do not send the new
fields and get exactly the 008 behaviour, also for texts up to 10,000 characters.

## R12. Memory (FR-027)

The context stays at the device class default (4,096 desktop, 2,048 phone); parts are sized to it
(R6) instead of growing it. The memory check of 002 already counts the KV cache for `n_ctx`
(`llm/memory.rs`), so nothing changes there; a test pins that a long check loads with the same
`n_ctx` as a short one.
