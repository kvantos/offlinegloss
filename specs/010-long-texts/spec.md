# Feature Specification: Long Texts — AI Writing Check for Whole Reports

**Feature Branch**: `010-long-texts`

**Created**: 2026-12-17

**Status**: Draft

**Input**: Roadmap feature 010: "AI writing check for texts over 10,000 characters, split by section
and never at a fixed length. Each check combines its results in its own way: grammar stays at five
sentences per request; tone per section; repeated sections by comparing pairs of sections; a part
counts as missing only when no section has it; the main message needs its own answer in research.
First measure whether splitting also finds more in shorter reports, and what it costs in time. Also
set the context size for Ollama, which is not sent today, so that a long text cannot be cut off
without a message."

This feature extends the writing check of [008](../008-writing-assistant/spec.md). "AI check" below
means its model part; "instant rules" means the part that needs no model.

## Clarifications

### Session 2026-12-17

- Q: How long may a text be for the AI check? → A: 30,000 characters (about 5,000 words).
- Q: How can the user make a long check shorter? → A: By choosing sections and by choosing checks,
  for example only grammar and spelling. The AI check runs only when the user switches it on.
- Q: What happens to other apps on the home server during a long check? → A: The check lets other
  requests in between its own requests to the model.

### Changed after research (2026-12-18)

- FR-006: asking every section for the required parts missed 5 of 6 missing parts, because small
  models accept some sentence in almost any section as a goal or next step. Parts are judged where
  readers look for them: goal and main message in the opening, next steps in the ending, evidence
  anywhere (research R3).
- FR-007: a request per section would mean over 50 requests for a long report. Tone is judged per
  part of at most 2,000 characters made of whole sections; findings still name their section
  (research R5).

### Changed after the evaluation (2026-12-24)

- FR-007: in each part the model names the harshest sentence and judges it alone, because it misses
  one harsh sentence when it judges the whole part (research F3). A tone that is too casual or too
  formal is no longer looked for in long texts.

### Decided before this spec

- 2026-12-16: Long texts are a feature of their own, not part of 008. Texts are split by section,
  never at a fixed length.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Check a whole report (Priority: P1)

The user has written a report of 4,000 words with headings. They run the AI check on the file. Today
it is refused. Now the instant findings come first, then a line says how many sections will be read
and about how long that takes. Results appear section by section, each with its place in the report.
At the end there is one result for the whole text: a goal stated in the introduction is not reported
as missing because the other sections do not repeat it.

**Why this priority**: it is the reason for the feature; today the AI check cannot read such a text.

**Independent Test**: check a report of about 25,000 characters with known problems in its first,
middle and last sections; compare the findings and their places with the expected list.

**Acceptance Scenarios**:

1. **Given** a report of 25,000 characters with headings, **When** the user runs the AI check,
   **Then** every section is read, and findings point to the right places in the whole text.
2. **Given** a report whose next steps are only in the last section, **When** it is checked, **Then**
   next steps are not reported missing.
3. **Given** a report without next steps in any section, **When** it is checked, **Then** they are
   reported missing once, not once per section.
4. **Given** one section with a demanding tone, **When** the report is checked, **Then** the tone
   finding names that section and quotes its words; the other sections get no tone finding.
5. **Given** two sections far apart that say the same, **When** the report is checked, **Then** they
   are reported as repeating each other, with both headings.
6. **Given** a long check is about to start, **Then** the user sees the number of sections and an
   estimated time, and during the check they see which section is being read.
7. **Given** a running check, **When** the user presses Ctrl-C, **Then** it stops at once, findings
   already shown stay, and the sections that were not read are named.
8. **Given** a text of more than 30,000 characters, **When** the AI check is asked for, **Then** the
   instant findings are shown, and the AI check is declined with the limit and the advice to choose
   sections.

---

### User Story 2 - Run only the checks I need (Priority: P1)

The user usually wants spelling and grammar, and only sometimes the judgement about missing parts or
tone. They name the checks they want, and nothing else runs. The model starts only when they switch
the AI check on.

**Why this priority**: a full check of a long report can take half an hour. Choosing makes it fit
everyday use, and it helps for short emails too.

**Independent Test**: choose only spelling and grammar for a text with one problem of every kind;
confirm that only these two are reported and that no other check used the model.

**Acceptance Scenarios**:

1. **Given** spelling and grammar are chosen and the AI check is on, **When** a text is checked,
   **Then** only spelling and grammar findings are shown, and the model is asked only about grammar.
2. **Given** the AI check is not switched on, **When** a text is checked, **Then** no model is loaded
   or asked, whatever checks are chosen.
3. **Given** grammar is chosen but the AI check is off, **Then** the instant part of the choice runs,
   and one line says that grammar needs the AI check and how to switch it on.
4. **Given** no check is chosen, **Then** everything runs as it does in 008.
5. **Given** an unknown check name, **Then** the tool names the checks that exist, and nothing runs.
6. **Given** checks were left out, **When** the check ends, **Then** the summary says which ones did
   not run, so that no finding is not mistaken for no problem.

---

### User Story 3 - Check only the section I changed (Priority: P2)

The user corrected one section after a full check. They name that section and get its findings in a
minute or two, instead of waiting for the whole report again.

**Why this priority**: correcting is done section by section, and it also opens texts that are longer
than the limit. The full check works without it.

**Independent Test**: check one named section of a long report; confirm that all findings lie in it
and that their places fit the whole file.

**Acceptance Scenarios**:

1. **Given** a report, **When** the user asks for its sections, **Then** they see a numbered list of
   headings with their lengths, at once and without a model.
2. **Given** a section named by its number or heading, **When** it is checked, **Then** all findings
   lie in that section, with their places in the whole text.
3. **Given** chosen sections, **Then** checks that need the whole text (missing parts, main message)
   do not run, and the summary says so.
4. **Given** two or more chosen sections, **Then** repeated sections are looked for among them only.
5. **Given** a heading that appears twice or does not exist, **Then** the tool shows the list of
   sections, and nothing is checked.
6. **Given** a text longer than 30,000 characters, **When** the chosen sections together are within
   the limit, **Then** the AI check runs on them.

---

### User Story 4 - Others can use the server during a long check (Priority: P2)

The user starts a long check on the home server and goes on reading on another device. A translation
asked for during the check waits for the model's current request, not for the whole check, and the
check then goes on by itself.

**Why this priority**: without it, one report blocks the model for everyone for up to half an hour.

**Independent Test**: start a long check on a server; from a second client ask for a translation;
confirm that it is answered before the check ends and that the check's findings are complete.

**Acceptance Scenarios**:

1. **Given** a long check on the server, **When** another app asks for an explanation, **Then** it is
   answered after the model's current request and does not get "busy" because of the check.
2. **Given** others were let in, **When** the check ends, **Then** its findings are the same as
   without them.
3. **Given** many requests from others, **Then** the check still moves on and ends.
4. **Given** the client of a long check disconnects, **Then** the check stops and frees the model.

---

### User Story 5 - No text is cut without a message (Priority: P2)

The user runs the server with Ollama. Ollama may silently leave out part of a request that is too
large for it, and the check would then report wrong things with no sign of trouble. OfflineGloss now
makes sure that the whole request fits, or says that it does not.

**Why this priority**: a wrong "missing part" caused by lost text cannot be recognized by the user.
It already affects longer texts within today's limit, also for translation.

**Independent Test**: send the longest allowed text through Ollama, with a fact only at its start and
another only at its end; confirm that both are seen.

**Acceptance Scenarios**:

1. **Given** Ollama as the engine, **When** a text of the longest allowed length is checked or
   translated, **Then** nothing is left out.
2. **Given** a model that cannot take a request in full, **Then** the user gets an error that says
   so, and never a result based on part of the text.

---

### Edge Cases

- A long text without headings: it is divided between paragraphs; the output names the parts by
  their first words.
- One section too long for one request: divided between its paragraphs, and only if one paragraph is
  too long, between sentences. A sentence is never divided.
- Very short sections: read together with their neighbours, to save time; findings still name the
  right section.
- Text before the first heading (title, introduction, an email's subject and greeting) counts as a
  section and is never skipped.
- Headings inside code blocks or quoted lines do not start a section.
- Subsections belong to the section above them when both fit into one request.
- A report with many sections: comparing every pair could take longer than all other checks. The time
  for this check is limited; if pairs were not compared, the summary says so.
- The model's answer for one section cannot be read: the other sections still count, and the section
  is named as not checked. A part is then not reported missing, because it may be in that section.
- A part is named in one section and contradicted in another: not judged.
- A long email, not a report: checked in the same way; greeting and closing are judged once.
- The text has exactly 10,000 or 30,000 characters: both are allowed.
- Dismissed findings (008) stay hidden, whether the text is checked in full or by section.
- The laptop goes to sleep or memory runs out during a long check: the same messages as in 008, and
  findings already shown stay.

## Requirements *(mandatory)*

### Functional Requirements

**Reading long texts**

- **FR-001**: The AI check MUST accept texts of up to 30,000 characters. Longer texts MUST be
  declined with the limit named, after the instant findings. The limit of the instant rules (100,000)
  does not change.
- **FR-002**: Texts MUST be divided at section headings. A section that does not fit into one request
  MUST be divided between paragraphs, and only then between sentences; never inside a sentence and
  never at a fixed length.
- **FR-003**: Every part of the user's own text MUST be read by each chosen check, or be named in the
  summary as not read.
- **FR-004**: Places of findings MUST refer to the whole text, also when only a part was read.
- **FR-005**: A short text that fits into one request MUST be checked as in 008, unless research shows
  that dividing is better (FR-012).

**Combining results**

- **FR-006**: A required part MUST be reported missing only when it is not where readers look for it:
  the goal and the main message in the opening, next steps in the ending, evidence anywhere in the
  text. A part stated there MUST NOT be reported missing because other sections do not repeat it. A
  missing part is reported at most once for the whole text. If the opening and ending could not be
  read, a part MUST NOT be reported missing; the result MUST say that it could not be decided.
- **FR-007**: Tone MUST be judged per part of at most 2,000 characters made of whole sections (a longer
  section is divided between paragraphs), and a mismatch MUST name the section of its quote and quote
  its words.
- **FR-008**: Repeated sections MUST be found also when they are far apart. A summary or conclusion
  may repeat other sections, as in 008.
- **FR-009**: There MUST be exactly one main message for the whole text, with the same rule for
  "early" as in 008. How it is found in a long text is decided in research.
- **FR-010**: If no intent is chosen, the model MUST propose one for the whole text, not per section.
- **FR-011**: The same problem MUST NOT be reported twice because a text was divided.
- **FR-012**: Before the plan is fixed, research MUST measure whether dividing also finds more in
  reports under 10,000 characters, and what it costs in time. It is used there only if it finds more
  problems without more wrong findings (SC-006).

**Choosing what runs**

- **FR-013**: Users MUST be able to choose which checks run, from instant rules and AI checks in one
  list, including "only spelling and grammar". Without a choice, everything runs as in 008.
- **FR-014**: The model MUST be used only when the user switches the AI check on for this run. A
  chosen check that needs it MUST be named as not run when it is off.
- **FR-015**: The model MUST NOT be asked anything that only a check that was left out needs.
- **FR-016**: Users MUST be able to list the sections of a text with number, heading and length,
  without a model.
- **FR-017**: Users MUST be able to check one or more sections by number or heading. The limit of
  FR-001 then applies to the chosen sections together. Checks that need the whole text MUST be left
  out and named.
- **FR-018**: The summary MUST name every check and section that did not run, and why.
- **FR-019**: The review (`write review`) MUST offer the same choices, and other wordings for one
  finding MUST work in texts of up to 30,000 characters.

**Time and progress**

- **FR-020**: When a text needs more than one part, the user MUST see the number of parts and an
  estimated time before the model starts, and during the check which part is being read.
- **FR-021**: Findings MUST appear as soon as a part is finished. Stopping MUST work at any moment and
  keep the findings so far.

**Server, API and MCP**

- **FR-022**: The API and MCP MUST offer the longer limit, the choice of checks, the choice of
  sections and the progress as additions to v1. Existing clients MUST work unchanged.
- **FR-023**: During a long check the server MUST let waiting requests use the model between two
  requests of the check. They MUST NOT be answered with "busy" because of the check alone.
- **FR-024**: A check that lets others in MUST still end, with the same findings, and MUST stop when
  its client leaves.
- **FR-025**: With a server that does not yet know this feature, the client MUST keep the instant
  findings and say what the server cannot do.

**Nothing cut silently**

- **FR-026**: No request may reach a model in shortened form without an error. This MUST hold for the
  built-in engine and for Ollama, and for every operation that sends text (check, wordings,
  translation, explanation).
- **FR-027**: The memory check before loading a model MUST count the memory that this needs. The
  feature MUST NOT need more memory than 008 does on the reference laptop.

**Quality and privacy**

- **FR-028**: The evaluation set MUST get at least 6 long texts (10,000 to 30,000 characters), written
  for it, with known problems in the first, middle and last parts, at least 2 of them complete and
  without a planted problem. The results MUST be shown separately from the short texts.
- **FR-029**: All privacy rules of 008 apply: texts, sections, headings and findings are not stored or
  logged.

### Key Entities

- **Section**: a heading with the text under it, its number, length and place in the whole text; or
  the text before the first heading.
- **Part**: what is read in one go: one section, several short ones, or a piece of a long one.
- **Check**: a named kind of finding the user can choose, marked as instant or needing the AI, and as
  working per section or on the whole text.
- **Coverage**: which checks and sections ran, which did not, and why; shown in the summary.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: A report of 30,000 characters is checked to the end in under 35 minutes on the reference
  laptop (16 GB, no GPU) with the recommended model, not counting loading the model.
- **SC-002**: On the long evaluation texts, at least 80 % of the missing parts are reported, and at
  most 20 % of the parts that are present are reported missing.
- **SC-003**: Planted problems in the last third of a long text are found about as often as those in
  the first third (at most 15 percentage points less).
- **SC-004**: At least 70 % of the planted repeated sections are found, and no more than one false pair
  is reported per three long texts.
- **SC-005**: The estimated time is within 40 % of the real time in at least 8 of 10 checks.
- **SC-006**: Results for the short evaluation texts are not worse than in 008. Dividing is used for
  reports under 10,000 characters only if it finds at least 10 percentage points more planted
  problems, with no more wrong findings and at most 25 % more time.
- **SC-007**: Choosing only spelling and grammar takes no longer than the grammar part of a full
  check, and with the AI check off, a result for 30,000 characters appears in under 2 seconds.
- **SC-008**: During a long check on the server, a request from another app starts after at most one
  request of the check to the model, in 100 % of tests.
- **SC-009**: In 100 % of tests with a text of the longest allowed length, facts at the very start and
  the very end both reach the model, or the user gets an error.
- **SC-010**: The recorded clients of 003 and 008 work unchanged with the new server.

## Assumptions

- Long texts are mostly reports and documentation in Markdown or plain text with headings, as in 008.
  Word and PDF files are out of scope.
- English only, as in 008.
- The time is mostly set by the model and the laptop. At about one minute per 1,000 characters
  (measured on two reports of 6,000 and 6,900 characters on 2026-12-16), 30,000 characters take about
  half an hour. Making the model faster is out of scope.
- Grammar needs the model; the instant rules cover only spelling and a few mechanical errors. Grammar
  is asked for five sentences at a time, so its time grows with the text.
- The known wrong findings of 008 on a long report (a false "no figures", a wrong change of tense) are
  used as first test cases. Splitting may or may not help; corrections from real use belong to 008.
- The check does not judge whether the sections are in a good order or whether the argument holds.
- Translation keeps its limit of 10,000 characters; only FR-026 touches it.
- Resuming a stopped check is out of scope, because texts and findings are not stored. The user can
  check the remaining sections by name.
- The numbers in SC-001 to SC-006 are first targets; research measures them before the plan is fixed.
- The GUI (004) will use the same choices later.
