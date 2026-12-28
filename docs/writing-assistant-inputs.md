# Writing assistant (008) and phrase finder (009): design inputs

Input for `/speckit-specify` of features 008 and 009 (see [roadmap](roadmap.md)). It distills
two sources into checks the tool can run:

- **N**: the maintainer's writing notes (course notes on email writing and on writing style).
  The notes stay private. This file paraphrases them and names each item's source.
- **I**: International Business Communication Standards (IBCS) 1.2, the text-related rules
  from the SAY, STRUCTURE, UNIFY (terms, numbers, dates) and SIMPLIFY chapters. IBCS is
  published under CC BY-SA 4.0 by the IBCS Association; rule ids (e.g. SA 3.2) are kept for
  reference. Its chart and table rules do not apply to text and are left out.

Principle (maintainer, 2026-12-10): **suggest and explain, never rewrite the whole text**. Every
finding has a category, the span it refers to, a reason, and at most a few suggested wordings.
The user accepts one, dismisses it, or edits the text.

## 1. How checks are made

| Engine | Used for | Why |
|---|---|---|
| **Rules** (core, deterministic) | sentence length and readability, adverbs, passive voice, filler words, simpler words, subject line length, missing greeting or closing, `!`, ALL CAPS, inconsistent number/date formats, list parallelism (surface level) | instant, offline, testable with fixtures (constitution V), the same result every time |
| **Local LLM** (structured JSON, like 002's `explain`) | intent and the parts it is missing, tone for the audience, the main message (first 2–3 sentences), logical order, MECE problems, suggested wordings for any finding | needs understanding of meaning; outputs are suggestions with reasons |

Rules flag first; the LLM can then be asked for a wording for a single finding, which keeps the
prompts small and fast on a laptop CPU.

## 2. Highlight categories (Hemingway-style) and their rules

| Color | Category | Rule (first version, English) | Source |
|---|---|---|---|
| yellow | long sentence | > 20 words; a paragraph > 5 sentences in an email, > 200 words in any other text (maintainer, 2026-12-26) | N "Simplify", "Readability" |
| red | hard to read | > 30 words, or ≥ 3 clauses (counts of commas + subordinators: after, before, since, while, because, which, that…), or high grade on a readability formula (Flesch–Kincaid grade per sentence) | N "Simplify: third-grade reading level is better" |
| purple | simpler word | word list: utilize → use, commence → start, in order to → to, very important → critical, very often → frequently… | N "remove unnecessary words", I SA 4.2 |
| blue | adverb / filler | filler list: just, very, basically, actually, really, obviously, honestly…; `-ly` adverbs (with an exception list) | N "remove words like" |
| blue | passive voice | `be` form + past participle. The reason says that passive is acceptable to avoid blaming ("the instructions weren't followed") | N "use active voice; passive can avoid pointing fingers" |
| blue | harsh wording | must, should, demand, require, necessity; `I want` → `I would like` | N "Organisation and style", "Request email" |
| green | grammar and mechanics | sentence starts lowercase; `!` in a professional email; missing article before a singular count noun (LLM); subject–verb agreement and tense (LLM); spelling (word list from installed dictionaries) | N "grammar questions", "Punctuation", "Capitalization" |
| green | vague wording | "relevant", "significant", "soon", "ASAP", "some" without a figure or date → ask for facts, figures and an exact date | I SA 4.2 "Use precise words" |
| green | consistency | mixed date formats (suggest ISO 8601 or one chosen style), mixed number formats, the same term spelled two ways or an abbreviation used before it is defined | I UN 1.1, UN 1.2 |
| green | parallelism | list items or a series of verbs mixing gerund / infinitive / noun forms ("running, swimming and to play"); list items mixing statement types (facts vs suggestions) | N "Parallel structure", I ST 1.2, ST 1.3 |
| green | redundant words | "sum of", "total", repeated words in every list item | I SI 4.1, SI 4.3 |

Readability summary for the whole text: sentences, words, grade, counts per category, estimated
reading time.

**Limits are advice, not errors** (maintainer, 2026-12-13): "a yellow card, not a red card; it
is a rule, but sometimes rules need to be broken". So:
- no finding blocks anything or counts as a failure; each one can be dismissed, and a dismissed
  finding stays dismissed for that text;
- the reason says what the rule is for ("long sentences are harder to scan in email"), so the
  user can decide whether it applies;
- limits come in **profiles**, which the user can change: *email* (sentence 20 words, body 5
  sentences, paragraph 5 sentences, grade ≈ 8) and *document* (sentence 25 words, paragraph 200
  words, no body limit, grade ≈ 10). The
  numbers are starting values to be tuned with the eval set.

## 3. Structure checks (all text types)

From I SAY/STRUCTURE and the N paragraph notes:

1. **Purpose first**: the main message or request is in the first 2–3 sentences
   (N "share your main message within the first 2–3 sentences"; I SA 3.2 "Say message first").
   Exception: bad news or cultures where directness is impolite (I SA 3.2). The tone setting
   decides this.
2. **Paragraph shape**: topic sentence → supporting details → conclusion or action (N
   "Strategies for creating effective writing").
3. **Introduction for longer texts**: situation → complication → question → answer
   (I SA 2.1–2.3, Minto's pyramid).
4. **Pyramid**: answer at the top, 2–4 supporting arguments, evidence under each
   (N "Pyramid Principle"; I ST 4.2).
5. **MECE**: sections or bullet groups should not overlap and should cover the topic
   (I ST 2, ST 3). LLM check; the reason names the overlapping items.
6. **Evidence and sources**: claims backed by figures; reports name sources (I SA 4.1, SA 4.4).
7. **Ending**: next steps and consequences, not only "thank you" (I SA 5.2; N "Conclusion").
8. **Transitions**: suggest a transition word where two sentences contrast or show a result
   (however, on the other hand, therefore, as a result) (N "Transition words").
9. **Sentence variety**: flag runs of ≥ 4 simple sentences or ≥ 3 complex ones
   (N "Sentence types").

## 4. Writing intents (templates)

The user picks an intent (or the LLM proposes one). Each intent has **required parts**, which
are reported as missing parts, plus **key language** to suggest. All email intents share the
base checks of §4.1.

### 4.1 Any email (base)

- **Subject line**: present; 30–50 characters or fewer; key words first; specific
  (who/what/when); optional prefix ([URGENT], REQUEST, FYI, DRAFT) (N "Subject lines",
  "Craft insightful subject lines").
- **Greeting** with the recipient's name; **closing**; **signature** (name, position, phone,
  company site; no quotes or pictures) (N "Effective emails", "Leverage email functions").
- **Structure: Context, Message, Actions, Details** (N): why the reader gets this email; the
  message in 1–2 sentences; actions; details in ≤ 3–4 bullet points.
- **Length**: body ≤ 5 sentences, or split it into sections or an attachment; suggest a meeting
  when the topic needs a long discussion (N "Write short emails").
- **Scannable**: white space, short sections, 2–3 key points emphasized, bullet lists of 3–5
  items with parallel wording (N "Create scannable emails", "Use bullet points").
- **"Yes" response**: few questions, each answerable briefly; mark the most important one
  and the optional ones (N "Readers", "Clarity expectations").
- **No response needed** → say so: "FYI", "No action required" (N).

### 4.2 Request

Required parts (missing → finding):
- **what** is requested (a clear ask, not only background);
- **who** owns it (name, optionally `@name`);
- **by when**: exact day, time and time zone; suggest one even for flexible tasks;
- alternatives when proposing a time (2–3 options);
- appreciation in the conclusion, with a reason ("Thank you for your time and effort").

Key language by politeness level (N "Request email"): `Please …` → `Could/Would you …?` →
`Could you please …?` → `Would you mind …ing?`; `I want` → `I would like`; several requests as
a numbered list or with "also". Avoid must/should/demand/require.

### 4.3 Introduction (yourself or two people)

Subject "Introducing X" / "X, meet Y"; first sentence says who writes and why (name + role on
first contact); controlling idea "I would like to introduce you to …"; development: background,
role, the value for the reader, contact details (N "Introduction").

### 4.4 Announcement

More direct and confident tone; subject with an action verb ("Join us…", "Meet…") and the
date; who, what, when, where, why; extra information people need (directions, guidelines);
positive close (N "Announcement").

### 4.5 Apology

Choose by responsibility (N "Apology emails"): unsure → "I am sorry if …"; certain → "I am
sorry that …" **followed by the corrective action**; small slip → "I am sorry about the …".
Missing part: what will be done to fix it. Apologize first, do not blame.

### 4.6 Reply

Acknowledge time-sensitive emails promptly, with the next step even when the answer is not
ready; answer questions inline and say so; only add a reply if it adds value; Reply All only
when everyone needs it, and say who was removed (N "Reply promptly and inline").

### 4.7 Out of office

Why unavailable, exact return date and time, contact for urgent matters, "Out of Office" in the
subject (N).

### 4.8 Report or documentation (from IBCS)

Not email-specific; for documents, design notes and status reports:
- a stated goal: inform, explain, or get a decision (I SA 1.1);
- an introduction mapping the situation, then the problem and the question (I SA 2);
- the message as a complete sentence, first (I SA 3.1, SA 3.2), proven by evidence (SA 4.1);
- **titles describe content and messages evaluate it**: a title says what (unit, measure,
  time); a message says what it means (I UN 2.1, UN 2.2);
- precise terms, a glossary for abbreviations, consistent number, unit and date formats
  (I UN 1.1, UN 1.2);
- MECE sections, a hierarchical outline, consistent list items (I ST 1–5);
- an ending with proposed decisions, next steps and consequences (I SA 5.2).

## 5. Audience and tone

The user picks an audience; the LLM checks the tone against it and explains any mismatch.

| Audience | Expectations |
|---|---|
| co-worker | friendly, direct, short; contractions are fine |
| manager | purpose and decision first, options with a recommendation, no unnecessary detail, polite requests (could/would) |
| customer / external | formal, no contractions, no `!`, full introduction on first contact, appreciation |
| general / announcement | direct and confident, action verbs |

**Contractions** (can't, won't, I'm) are a register choice, not an error. Older business-writing
courses taught avoiding them in formal letters; current style guides (plain-language guidance,
many corporate style guides) accept or recommend them for a friendly, natural tone. So the tool
only *mentions* them, as a low-priority tone note, when the audience is *manager* or
*external* and the rest of the text is formal; never for co-workers (maintainer, 2026-12-13).

Cross-cutting tone checks: negative or demanding language (N "avoid negative or demanding
language"), blame (suggest neutral passive), culture (I SA 3.2: directness; N "consider
culture"), readers' questions answered: what are they reading, why, what should they do (N
"remember your audience").

## 6. Prompt design notes (for 008's research)

Superseded where they differ by 008's [research](../specs/008-writing-assistant/research.md) (S1, R4):
several small requests instead of one analysis prompt, and quotes per part instead of a list of
missing parts.

- One **analysis prompt** per intent and audience: input = text + the rule findings; output =
  JSON `{intent, missing_parts:[{part, reason}], tone:{fits, reason}, main_message, findings:
  [{span, category, reason, suggestions:[…]}]}`, constrained by a GBNF grammar as 002's
  `explain` is. The prompt is built in core from the tables above (constitution II: prompts in
  one place), versioned and snapshot-tested.
- One **wording prompt** per finding: input = the sentence, the category and the reason;
  output = up to 3 alternatives that keep the meaning; never touches other sentences.
- Few-shot examples come from the notes (request politeness levels, apology forms, subject
  lines).
- Evaluation: an eval set of short emails with known problems (missing deadline, no ask,
  passive blame, wrong tone) and the expected findings, like 002's eval, so models can be
  compared (`eval compare` from 007).

## 7. Phrase finder (009) inputs

From the same notes: transition words by function (comparing: like, similar to; contrast:
however, on the other hand; result: therefore, as a result), request phrases by politeness
level, apology forms, appreciation phrases ("Thank you for your …", "I appreciate your …"),
positive wishes (hope, wish, look forward to), announcement verbs (join, meet, try). These form a
built-in **phrase bank** grouped by function, next to synonyms (offline thesaurus) and LLM
results (idioms, phrasal verbs, sayings), each with meaning, register (formal/neutral/informal)
and an example.

## 8. Out of scope (the tool sees only the text)

Professional email address, To/CC/BCC choices, fonts and colors. These can appear as a static
checklist in the GUI (004), not as findings.
