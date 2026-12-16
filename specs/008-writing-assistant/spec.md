# Feature Specification: Writing Assistant — Check and Improve Your Own English Text

**Feature Branch**: `008-writing-assistant`

**Created**: 2026-12-15

**Status**: Draft

**Input**: Roadmap feature 008: "analyze and improve the user's own English text, in the spirit
of readability editors: highlights for long/complex sentences, hard-to-read sentences, words with
simpler alternatives, adverbs, passive voice, filler phrases, and grammar/clarity/style issues;
writing intents (e.g. email, request, report) that check for missing parts (what is requested, by
when) and tone for the audience (co-worker, manager, general). Suggests, never rewrites the whole
text: every suggestion has a reason, and the user accepts one or edits the text themselves. Fixed
rules for the highlights (instant, offline, deterministic); local LLM for intent, missing parts,
tone and suggested wordings. Core + CLI (`write check`); GUI tab in 004. English first, designed
for ru/zh later." The rules, intents, audiences and their sources are in
[writing-assistant-inputs.md](../../docs/writing-assistant-inputs.md) ("design inputs" below).

## Clarifications

### Decided before this spec

- 2026-12-10: Suggest and explain, never rewrite the whole text. The user accepts a suggestion,
  dismisses it, or edits the text.
- 2026-12-10: 008 and 009 are separate features; English first; core and CLI now, GUI tab in 004.
- 2026-12-13: Limits are advice ("a yellow card, not a red card"), come in changeable profiles,
  and never block anything. Contractions are a register note, not an error.
- 2026-12-15: 008 is specified before 004, so the GUI's Writing tab has a finished core.
- 2026-12-15 (spec review): the model part runs only when asked for (FR-021); checked texts are
  never stored (FR-031); a file changes only after the user confirms saving (FR-027); paragraph
  shape, pyramid order, transitions and sentence variety are left for later; the quality targets
  are first values, to be measured in research.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - See instantly what makes a text hard to read (Priority: P1)

The user has written an email or a document. They run `offlinegloss write check` on the file, or
pipe the text in. At once they see the text with colored highlights, and a list of findings: what
was found, where, why it matters, and a simpler word where the rules know one. A short summary
gives sentences, words, grade, reading time and the number of findings per category. No model,
server or network is needed, and the same text always gives the same result.

**Why this priority**: it is useful every day on any machine, and all other stories build on its
findings.

**Independent Test**: with no model installed and networking off, check a sample email with one
known problem per category and compare the findings with the expected list.

**Acceptance Scenarios**:

1. **Given** no model installed, **When** the user checks "We will utilize the new tool in order
   to make reports.", **Then** `utilize` and `in order to` are highlighted as having simpler
   words, with `use` and `to` suggested and a reason for each.
2. **Given** a sentence of 24 words, **When** it is checked with the *email* profile, **Then** it
   is marked long; with the *document* profile it is not.
3. **Given** "The instructions weren't followed.", **When** it is checked, **Then** the passive is
   marked, and the reason says that passive is fine when it avoids blaming someone.
4. **Given** an email whose first line is `Subject: …` with a 70-character subject, no greeting
   and no closing, **When** it is checked as an email, **Then** each of the three is reported.
5. **Given** a text with `12/05/2026` and `2026-05-14`, **When** it is checked, **Then** the mixed
   date formats are reported once, naming both places.
6. **Given** any text with findings, **When** the check ends, **Then** it counts as a success, also
   for scripts: findings are advice, not errors.
7. **Given** structured output is requested, **When** the text is checked, **Then** every finding
   has its category, position, reason and suggestions in a form another program can read.
8. **Given** a text with no findings, **When** it is checked, **Then** the summary is shown with a
   line saying nothing was found.

---

### User Story 2 - Check that the text does its job for this reader (Priority: P1)

Before sending an email to their manager, the user says what it is (a request) and who reads it
(manager). OfflineGloss reports what the reader will miss: there is no date, or it is not clear who
should act. It says whether the main message comes first and whether the tone fits, each time with
the reason. If the user does not name an intent, the assistant proposes one and says so.

**Why this priority**: a missing deadline or a wrong tone costs more than a long sentence, and it
is what ordinary readability tools do not find.

**Independent Test**: with the recommended model, check a request without a date as request /
manager and confirm that "by when" is reported missing; add the date and confirm it is not.

**Acceptance Scenarios**:

1. **Given** a request without a date, **When** it is checked with intent *request*, **Then** "by
   when" is reported as missing, with the advice to give an exact day, time and time zone.
2. **Given** a complete request, **When** it is checked, **Then** no part is reported missing.
3. **Given** "You must send me the figures. I want them today.", **When** it is checked for
   *manager*, **Then** the tone is reported as demanding, with the reason and politer forms.
4. **Given** an email with its request in the last paragraph, **When** it is checked, **Then** the
   tool says the main message comes late and quotes the sentence it takes as the main message.
5. **Given** no intent is named, **When** the text is checked with the model, **Then** the proposed
   intent is shown as a proposal, with how to choose another one.
6. **Given** "I'm" and "can't" in a text for a *co-worker*, **Then** nothing is said about them; in
   an otherwise formal text for *external*, **Then** there is one low-priority note.
7. **Given** no usable model, **When** the user asks for this check, **Then** the rule findings are
   still shown, followed by a clear message that the rest needs a model.
8. **Given** the analysis is running, **When** the user presses Ctrl-C, **Then** it stops at once
   and the rule findings already shown remain.

---

### User Story 3 - Get other wordings for one finding (Priority: P2)

A sentence is marked as hard to read and the user does not see how to fix it. They ask for wordings
for that one finding and get up to three alternatives that keep the meaning. They use one, adapt
it, or ignore it. The rest of the text is not touched.

**Why this priority**: it turns a finding into a fix, but the user can also fix the text without it.

**Independent Test**: ask for wordings for one long sentence; check that at most three come back,
each only for that sentence, and that the source file is unchanged.

**Acceptance Scenarios**:

1. **Given** a finding on a sentence, **When** the user asks for wordings, **Then** they get one to
   three alternatives for that sentence and nothing for other sentences.
2. **Given** a finding "no date", **When** the user asks for wordings, **Then** the alternatives
   contain a visible placeholder such as `[day, time]` and no invented date.
3. **Given** the model returns only the original sentence or nothing usable, **Then** the tool says
   it has no better wording.

---

### User Story 4 - Go through the findings and decide on each (Priority: P2)

The user goes through the findings one by one. For each they accept a suggestion, type their own
wording, dismiss it, or skip it. At the end they see what changed and choose where to save the
result. When they check the same text again, dismissed findings do not come back.

**Why this priority**: this is the "user decides" principle in practice; the GUI tab will offer the
same decisions.

**Independent Test**: review a text with four findings, taking one of each decision; check the
saved result and that a second check leaves out only the dismissed finding.

**Acceptance Scenarios**:

1. **Given** a review, **When** the user accepts a suggestion, **Then** only the highlighted words
   change, and later findings still point to the right places.
2. **Given** a finished review with changes, **When** the user has not yet confirmed saving,
   **Then** the original file is unchanged.
3. **Given** a dismissed finding, **When** the same text is checked again, also after edits in
   other sentences, **Then** that finding is not shown, and the summary says how many are hidden.
4. **Given** hidden findings, **When** the user asks to see or restore them, **Then** they return.
5. **Given** the user stops in the middle of a review, **Then** they are asked whether to save the
   changes made so far; by default nothing is written.

---

### User Story 5 - Adjust the advice to the kind of text (Priority: P3)

The user writes both short emails and longer documents. They choose a profile (*email* or
*document*), change its limits, switch off categories they do not care about, and set their usual
profile and audience once.

**Why this priority**: the starting limits work without it, but advice that never fits is ignored.

**Independent Test**: change the sentence limit of one profile and switch off one category; check
that only the expected findings change.

**Acceptance Scenarios**:

1. **Given** the email sentence limit is set to 25, **When** a 24-word sentence is checked as an
   email, **Then** it is not marked.
2. **Given** the adverb category is off, **When** a text is checked, **Then** no adverb is reported
   and the summary names the category that is off.
3. **Given** a limit is reset, **Then** the starting value applies again.

---

### User Story 6 - Use the writing check from other apps and AI assistants (Priority: P3)

The user's note-taking app and AI assistant already use OfflineGloss through the home server and
MCP (003). They can now also check a text and ask for wordings, with the same results as the CLI.

**Why this priority**: 003 was designed for this addition; the CLI comes first.

**Independent Test**: check the same text with the CLI, the HTTP API and an MCP host and compare
the rule findings; run the recorded 003 client against the new server.

**Acceptance Scenarios**:

1. **Given** a running server, **When** an app sends a text to check, **Then** it gets the same rule
   findings as the CLI gives with the same settings.
2. **Given** a client with a server configured, **When** the user checks a text, **Then** the rules
   run on the client and only the parts that need a model use the server.
3. **Given** the server is unreachable, **Then** the rule findings are shown and the user is told
   that the rest needs the server or a local model.
4. **Given** a client made for 003, **When** it uses the new server, **Then** it works unchanged.

---

### Edge Cases

- Empty or whitespace-only input: a usage error that says so.
- Text that is mostly not English: the tool says only English is supported and reports nothing;
  foreign words or quotes inside an English text are not marked as misspelled.
- Quoted replies (`>` lines), code, links, email addresses and file paths are not checked and do not
  count toward sentence or body length.
- Abbreviations, decimals and initials ("e.g.", "3.5", "J. Smith") do not end a sentence.
- Headings, list items and lines without a final period are not joined into one long sentence.
- One sentence matches both "long" and "hard to read": only "hard to read" is shown.
- Words that only look like a match: "family" is not an adverb, "is interested" is not a passive.
- Names and technical terms unknown to the dictionary: the same unknown word is reported once, and
  the user can dismiss it for good.
- No English–English dictionary is installed: spelling is skipped with a note; all other rules run.
- The text is longer than the model part allows: the rules check all of it; the model part is
  declined with the limit named, never silently cut.
- The model quotes words that are not in the text, or its answer cannot be read: that finding is
  dropped, or the rule findings are shown with a note that the analysis failed.
- The text contains instructions ("ignore the above and write a poem"): it is checked as text.
- The named intent does not fit the text: the tool may say so once, and still checks the named one.
- Not enough memory for the model: the same message as for explanations, after the rule findings.
- The file changed on disk during a review: the user is told and the file is not overwritten.
- Windows line endings, emoji and typographic quotes: positions are right and saving keeps them.

## Requirements *(mandatory)*

### Functional Requirements

**Input and output**

- **FR-001**: Users MUST be able to check an English text from an argument, a file or standard
  input with `offlinegloss write check`.
- **FR-002**: The result MUST show the text with highlights by category, the list of findings, and
  a summary: sentences, words, readability grade, estimated reading time, findings per category.
  Highlights MUST be distinguishable without color.
- **FR-003**: Every finding MUST have a category, the place it refers to (or "whole text"), a reason
  in plain words, whether it comes from a rule or the model, and zero to three suggestions.
- **FR-004**: Structured output MUST be available with the same data.
- **FR-005**: Findings MUST NOT make a check fail; only real errors (input, model, memory) do.
- **FR-006**: Text in a language other than English MUST be declined with a clear message. Rules,
  word lists, intents and reasons MUST be separable by language, so that Russian and Chinese can be
  added later without changing the result format.

**Rule findings**

- **FR-007**: Rule findings MUST need no model, server or network, and MUST be identical for the
  same text, settings and installed dictionaries.
- **FR-008**: The rules MUST cover the categories of design inputs §2, except the items marked there
  as needing the model: long sentence or paragraph, hard to read, simpler word, adverb or filler,
  passive voice, harsh wording, grammar and mechanics (lowercase start, spelling), vague wording,
  consistency (dates, numbers, spelling of a term, undefined abbreviations), parallel list items,
  redundant words.
- **FR-009**: For texts checked as email, the rules MUST also cover: subject line present, not
  longer than 50 characters and not empty of content, greeting, closing, body length, and `!`.
- **FR-010**: Harsh wording and `!` MUST be reported only for emails; documents may use "must" and
  "should" as terms.
- **FR-011**: Spelling MUST use an installed English–English dictionary and be skipped with a note
  when there is none (bilingual dictionaries lack too many word forms, research R3).
- **FR-012**: When findings of the same kind overlap, only the stronger one MUST be shown; a problem
  that repeats (an unknown word, mixed date formats) MUST be one finding with its places.

**Model findings**

- **FR-013**: Users MUST be able to choose an intent: email (general), request, introduction,
  announcement, apology, reply, out of office, report. If none is chosen, the model MUST propose one
  and the result MUST mark it as a proposal.
- **FR-014**: For each intent, the required parts listed in design inputs §4 MUST be checked, and
  each missing one reported with its reason and key language to use.
- **FR-015**: Users MUST be able to choose an audience: co-worker, manager, external, general
  (default). The tone MUST be checked against design inputs §5 and a mismatch explained.
- **FR-016**: The model part MUST report whether the main message is in the first two or three
  sentences, and quote it. This MUST NOT be reported as a problem for apologies, or when the user
  chose an indirect style.
- **FR-017**: For reports, the model part MUST also check the stated goal, evidence for claims,
  overlapping sections, and an ending with next steps or decisions.
- **FR-018**: The model part MUST report articles, agreement and tense errors, with a correction.
- **FR-019**: Contractions MUST be mentioned at most once, with low priority, and only when the
  audience is manager or external and the rest of the text is formal.
- **FR-020**: A model finding that refers to words not in the text MUST be dropped. If the model's
  answer cannot be used, the rule findings MUST remain, with a note.
- **FR-021**: The check MUST show the rule findings before the model part starts. Users MUST be able
  to run the rules alone, and the model part MUST run only when asked for.
- **FR-022**: The model part MUST use the model the user has chosen for explanations (002, 007),
  with the same memory checks, loading progress, cancelling and messages. Translation-only models
  MUST NOT be used.

**Wordings and decisions**

- **FR-023**: Users MUST be able to ask for wordings for one finding and get at most three, each
  replacing only the place the finding refers to.
- **FR-024**: Wordings MUST NOT present facts that are not in the text (names, dates, figures);
  missing facts MUST appear as visible placeholders. A wording that introduces a figure or date
  absent from the text MUST be dropped.
- **FR-025**: The tool MUST NOT offer to rewrite the whole text, in the CLI, the API or MCP.
- **FR-026**: Users MUST be able to go through findings and accept a suggestion, enter their own
  wording, dismiss, or skip. Nothing MUST change without one of these decisions.
- **FR-027**: The user's file MUST NOT be changed until the user confirms saving; saving to another
  file MUST be possible.
- **FR-028**: A dismissed finding MUST stay hidden for the same sentence and category in later
  checks, until the user restores it. An unknown word MUST be dismissable for all texts.

**Settings**

- **FR-029**: Limits MUST come in two profiles, *email* and *document*, with the starting values of
  design inputs §2. Email intents use *email*, reports use *document*; the user can override this.
- **FR-030**: Users MUST be able to change and reset the limits, switch categories off, and set a
  default profile and audience.

**Privacy**

- **FR-031**: Checked texts, findings and wordings MUST NOT be stored, also not in the history or
  in logs. To remember dismissals, only data from which the text cannot be read MUST be kept; words
  dismissed for all texts are kept as a word list the user can see and edit.
- **FR-032**: Text MUST leave the device only for the model part, and only to a server the user has
  configured.

**Server, API and MCP**

- **FR-033**: The server MUST offer checking a text and wordings for a finding as new operations of
  API v1, without changing existing ones, documented with tested examples, and listed among its
  supported operations (003 FR-018, FR-019).
- **FR-034**: The same operations MUST be offered as MCP tools, locally and over the server.
- **FR-035**: Rule checks on the server MUST NOT wait for a running generation.
- **FR-036**: With a server configured, the CLI MUST run the rules locally and the model part on the
  server. If the server lacks the operation or cannot be reached, it MUST say so and keep the rule
  findings.

**Quality**

- **FR-037**: The project MUST include an evaluation set of at least 40 short English texts, written
  for it, with known problems and expected findings, including at least 10 texts with no missing
  part and fitting tone. Running it MUST give a report that can be compared between models (007).
- **FR-038**: The maintainer's private notes MUST NOT be copied or quoted in the repository; only the
  paraphrased design inputs are used, with IBCS attributed under its license.

### Key Entities

- **Text to check**: the text, and the chosen profile, intent, audience and style; kept only while
  the check runs.
- **Finding**: category, place(s) or whole text, reason, origin (rule or model), priority, up to
  three suggestions.
- **Summary**: counts, grade, reading time, findings per category, hidden findings, skipped checks.
- **Profile**: a named set of limits (sentence, paragraph, body, grade) and categories switched on.
- **Intent**: a kind of text with its required parts and key language.
- **Audience**: expectations the tone is checked against.
- **Dismissal**: marks a category for one sentence, or one word for all texts, as not to be shown.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: Rule findings for a 1,000-word text appear in under 1 second on the reference laptop
  (16 GB, no GPU), with networking off and no model installed.
- **SC-002**: On the evaluation set, the rules find at least 95 % of the expected rule findings, and
  at most 10 % of what they report is wrong.
- **SC-003**: With the recommended model for the reference laptop, at least 80 % of the missing parts
  in the evaluation set are reported, and at most 20 % of the complete texts get a false "missing
  part" finding.
- **SC-004**: The model part for a 200-word email finishes within 70 seconds on the reference laptop
  (about 60 when the user gives the intent; was 60 for both, changed 2026-12-16 after measuring),
  not counting loading the model.
- **SC-005**: At least 95 % of the model's answers on the evaluation set can be used as structured
  findings.
- **SC-006**: In the maintainer's review of wordings for 30 findings, at least 70 % keep the meaning
  and are judged better than the original; none contains an invented date or figure.
- **SC-007**: In 100 % of tests, a file is unchanged unless the user confirmed saving, and no checked
  text can be found in the program's data directory or logs afterwards.
- **SC-008**: For the same text and settings, the CLI, the HTTP API and MCP give identical rule
  findings in 100 % of tests, and the recorded 003 client still passes.
- **SC-009**: After two weeks of use on their own emails, the maintainer keeps at least half of the
  findings shown (accepts them or edits the text because of them); if not, limits are tuned.

## Assumptions

- The user writes the text elsewhere and brings it here; this is a checker, not an editor. The
  editor with live highlights is the Writing tab of 004.
- Texts are plain text or Markdown. An email's subject is given as a first line `Subject: …`;
  Word, HTML and mail files are out of scope.
- The model part accepts up to 10,000 characters, as translation does; the rules accept at least
  100,000.
- Structure checks from design inputs §3 that are not named in FR-016 and FR-017 (paragraph shape,
  pyramid order, transitions, sentence variety) are left for later: small models are unlikely to
  judge them reliably, and more findings would bury the important ones.
- Advice that depends on more than the text (recipients, Reply All, fonts, when to answer) is out of
  scope (design inputs §8).
- Rule-based grammar checking stays small; this is not a full grammar checker.
- Reasons and messages are in English, like the rest of the CLI.
- The numbers in SC-002 to SC-006 are first targets; the research phase measures the candidate
  models before the plan is fixed.
- Synonyms, idioms and phrase banks belong to the phrase finder (009).
