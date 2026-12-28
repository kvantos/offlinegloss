# Feature Specification: Text Structure — Paragraphs, Raw OCR Text and Suggested Breaks

**Feature Branch**: `011-text-structure`

**Created**: 2026-12-24

**Status**: Draft

**Input**: Maintainer, 2026-12-24: "Long texts do not always have headings; if I type a new text I may
not put headings in the first place. Anchoring to headings is a bad idea, let's anchor on logical
text blocks like paragraphs. If the model has a long enough context window, we can group several
paragraphs. Sometimes I have raw output from OCR: a solid text block, so the first step would be to
find those paragraphs and sentences. Having continuous text is also not good style; we should suggest
[splitting] as part of improving the text. We need at least basic Russian text repair, like this OCR."

This feature changes how the writing check of [008](../008-writing-assistant/spec.md) and
[010](../010-long-texts/spec.md) finds places in a text, and adds the repair of raw text. "AI check"
means the part that needs a model; "instant" means without one.

## Clarifications

### Session 2026-12-24

- Q: What are long texts anchored on? → A: Logical text blocks (paragraphs). Headings help when they
  exist, but nothing depends on them.
- Q: May the text be split automatically? → A: For checking, yes, without touching the text. In the
  user's text only as a suggestion that they accept or skip, with a reason.
- Q: Which languages? → A: Finding sentences and paragraphs and repairing raw text: English and
  Russian, and Chinese where it applies. Overlong paragraphs are reported in all three (changed
  2026-12-26). All other parts of the writing check stay English in this feature.
- Q: Spelling and grammar for Russian and Chinese? → A: Wanted soon, as a feature of its own right
  after this one (proposed as 012). It needs the sentences this feature finds.
- Q: May the maintainer's OCR text (a Russian book of 1936) be a test text? → A: It stays on the
  maintainer's computer and is used for measuring there. The repository gets made texts with the same
  kinds of damage, whose right answers are known.

- Q: Can another language, for example Spanish, be added without changing the rest? → A: Yes, that is
  a goal: FR-023, FR-024 and SC-011. No further language is added in this feature.

### Session 2026-12-26

- Q: Why is a too long paragraph reported only in English texts? → A: There is no need for that limit.
  It is reported in every supported language (US4, FR-018, FR-020, SC-009).
- Q: How can a text be divided into paragraphs without a model, when a paragraph is a logical unit?
  → A: Mostly the author or the printed page has marked the borders, and these marks are read. Only a
  block without marks needs a guess, from changes in its words; such paragraphs are shown as assumed
  (FR-001).
- Q: Which files? → A: Plain text, Markdown and Org files (`.org`): FR-025.

### Session 2026-12-27

Four changes after the measurements in [research.md](research.md), agreed by the maintainer:

- Q: The check of 008 already reports English paragraphs of more than five sentences, a limit from the
  maintainer's notes. Is a second rule needed? → A: No. That rule is extended: it says where to break,
  and it works in Russian and Chinese too. Its limit is different for emails and for everything else, see
  the next answer. False findings are counted on work texts, because
  encyclopedia articles have longer paragraphs on purpose (US4, FR-018, SC-009).
- Q: Does the limit of five sentences fit every text? → A: No, it is for emails. Everything else follows
  the usual advice for paragraphs of 100 to 200 words: more than 200 words is too long, or 350
  characters in Chinese (US4, FR-018).
- Q: Evenly spaced breaks also reach the first target for proposed breaks. What shows that proposals
  are good? → A: Exact hits, and more of them than evenly spaced breaks have (SC-006).
- Q: What happens to a picture caption in the middle of a sentence? → A: It is moved behind the
  paragraph. This changes the order of the words, so it is always doubtful and can be refused (US2,
  FR-009, FR-010).
- Q: What if the OCR lost both blank lines and indents? → A: Then some paragraph starts cannot be
  seen. The target applies where one of them is left (SC-005).

### What was measured before this spec

- Without its headings, a report of 24,000 characters with 53 sections becomes one section: repeated
  sections are never compared, sections cannot be chosen, and findings name no place.
- The OCR text has 81,000 characters and 2,134 lines. 307 lines end in a hyphen. Simple rules rejoined
  289 words and found 149 paragraphs, of which 23 start in the wrong place, mostly where a picture or
  a narrow column interrupts the text.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Check a long text without headings (Priority: P1)

The user has typed a long text in paragraphs, without headings. They run the check. It works as well
as with headings: every finding says in which paragraph it is, passages that say the same are found
wherever they are, and one changed paragraph can be checked alone.

**Why this priority**: new texts often have no headings, and today such a text loses half of the long
check. It is the base for everything else in this feature.

**Independent Test**: check the long evaluation reports with and without their headings and compare
the findings.

**Acceptance Scenarios**:

1. **Given** a report of 24,000 characters without headings, **When** it is checked, **Then** each
   finding names the number of its paragraph and the first words of that paragraph.
2. **Given** two passages far apart that say the same, in a text without headings, **When** it is
   checked with AI, **Then** they are reported as a repeat, both with their paragraphs.
3. **Given** a text with headings, **Then** findings name the heading and the paragraph, and the
   results are not worse than before this feature.
4. **Given** any text, **When** the user asks for its structure, **Then** they see at once, without a
   model, its paragraphs with number, length and first words, under their headings if there are any;
   paragraphs that are only assumed are marked as such.
5. **Given** the numbers of one or more paragraphs or a range, **When** the user checks only these,
   **Then** all findings lie in them, and their places fit the whole text.
6. **Given** a report without headings, **Then** its goal, next steps and main message are still judged
   once for the whole text, not per paragraph.
7. **Given** an `.org` file with headings, lists, tables, source blocks and properties, **When** it is
   checked, **Then** its headings are used as headings, and tables, source blocks and properties get no
   findings.

---

### User Story 2 - Turn raw OCR text into readable text (Priority: P1)

The user has scanned a few pages. The text has a line break at the end of every printed line, words
split by hyphens, page numbers and scraps of characters where pictures were. They run the repair and
get a clean text of whole sentences in paragraphs, and a list of what was changed and why. The
original file stays as it was.

**Why this priority**: without it, no other part of the tool can read such a text; and it is useful
alone, also for texts that are only to be read or translated.

**Independent Test**: repair made texts with known damage in English and Russian, and compare with the
undamaged originals.

**Acceptance Scenarios**:

1. **Given** sentences broken over several lines, **When** the text is repaired, **Then** each sentence
   is on one line of its paragraph.
2. **Given** a word split at the end of a line ("фотографиро-" / "вания"), **Then** it is one word
   again; a word that is written with a hyphen ("из-за", "well-known") keeps it.
3. **Given** page numbers and lines without words, **Then** they are taken out, listed, and can be put
   back one by one.
4. **Given** a line that may be noise or text, **Then** it stays, and is marked as doubtful.
5. **Given** a paragraph that goes on after a page number or a picture, **Then** its two halves are
   joined.
6. **Given** a finished repair, **Then** the user sees how many changes of each kind were made, can
   look at each with its reason and its line in the original, and decides whether to save.
7. **Given** a text that needs no repair, **Then** the tool says so and changes nothing.
8. **Given** no model is installed, **Then** the repair works.
9. **Given** a picture caption between the two halves of a sentence, **Then** the sentence is whole
   again and the caption stands behind its paragraph; the move is marked as doubtful, and refusing it
   leaves the caption where it was.

---

### User Story 3 - Split one solid block (Priority: P2)

The user has a text without any paragraph: an OCR result that lost them, or a long note typed in one
go. The tool proposes where new paragraphs could start.

**Why this priority**: it needs a judgement about topics, which can be wrong, so it comes after the
certain repairs. The check of US1 needs it only for such texts.

**Independent Test**: take the paragraph breaks out of texts and count how many proposed breaks are at
or next to an original one.

**Acceptance Scenarios**:

1. **Given** a text of 5,000 characters in one block, **When** the user asks for breaks, **Then** each
   proposal shows the sentence that would start the new paragraph and a reason.
2. **Given** the proposals, **When** the user goes through them, **Then** each can be accepted or
   skipped alone, or all accepted together, and nothing is saved without a yes.
3. **Given** such a text is checked without breaks being accepted, **Then** the check divides it for
   itself, says so, and leaves the text as it is.
4. **Given** accepted and saved breaks, **When** the text is checked again, **Then** the same
   paragraphs are used.
5. **Given** any proposal, **Then** it lies between two sentences, never inside one.

---

### User Story 4 - Be told that a paragraph is too long (Priority: P2)

In the normal check, a paragraph that is too long gets a style finding: it is hard to read, and a new
paragraph could start at a named sentence. Too long means more than five sentences in an email, and more
than 200 words (350 characters in Chinese) in any other text. English texts already get this finding, but
without the place to break. The user accepts, skips or dismisses it like any other
finding. This works in English, Russian and Chinese texts, without a model.

**Why this priority**: it brings the idea into everyday writing, but each part of it exists in US3.

**Independent Test**: check texts with one planted overlong paragraph and texts without one, in each
supported language.

**Acceptance Scenarios**:

1. **Given** an English, Russian or Chinese text with one overlong paragraph that has two topics,
   **When** it is checked, **Then** one finding quotes the first words of the sentence where a new
   paragraph could start, and says why.
2. **Given** the review, **When** the finding is accepted, **Then** the break is in the saved text and
   nothing else in that paragraph changed.
3. **Given** paragraphs within the limit, **Then** there is no such finding. A paragraph of eight short
   sentences gets one in an email and none in a report.
4. **Given** a long list, table, quotation or code block, **Then** there is no such finding.
5. **Given** a Russian or Chinese text, **When** it is checked, **Then** the result says that only its
   paragraphs were checked, and not style, spelling or grammar, also when there is no finding.

### Edge Cases

- Mixed text: some pages have good paragraphs, others are solid blocks: each block is judged alone.
- Verses, addresses, lists and tables have short lines on purpose: they are not joined. In doubt the
  lines stay.
- A hyphen at the end of a line where both readings are words: the more certain one is used and the
  change is marked as doubtful.
- Dialogue: a line that starts with a dash is a paragraph of its own.
- Headings in raw text, such as a line in capitals: kept as a line of its own, not joined.
- Abbreviations, initials and figures ("т. е.", "Рис. 22.", "Dr. Smith", "1 : 10") do not end a
  sentence.
- Chinese: lines are joined without a space, and sentences end with 。！？.
- Two languages in one text: the rules of each paragraph follow its own language.
- Misread letters ("гредметов"), wrong capitals and wrong punctuation are not repaired here; they stay
  as they are for the spelling and grammar of the next feature.
- Columns that OCR mixed line by line: not repaired; the doubtful lines are marked.
- The text ends in the middle of a sentence: the end stays as it is.
- One sentence longer than what a model reads at once: as in 010.
- An empty text, or one with only noise: a clear message, nothing is saved.
- The same mark means different things: a line starting with `*` is a heading in an Org file and a list
  item in Markdown; `#` starts a comment in Org and a heading in Markdown. The format decides.
- Raw OCR text pasted into an Org or Markdown file: only the text is repaired, the marks stay.
- Findings dismissed before this feature stay hidden.

## Requirements *(mandatory)*

### Functional Requirements

**Structure**

- **FR-001**: Every text MUST be divided into sentences and paragraphs without a model: sentences by
  punctuation, paragraphs by the marks in the text (blank lines, indents, line lengths). Where a block
  has no such marks, its paragraphs are only assumed, from changes in its words, and MUST be shown as
  assumed. Headings, where they exist, MUST be used as additional borders; no function may need them.
- **FR-002**: Users MUST be able to list the structure of a text: paragraphs with number, length and
  first words, and headings if there are any.
- **FR-003**: Every finding in a text of more than one paragraph MUST name its paragraph, and its
  heading if it has one.
- **FR-004**: Users MUST be able to check chosen paragraphs by number or range. Choosing sections as in
  010 MUST still work.
- **FR-005**: Neighbouring paragraphs that belong together MUST be read together, in parts of whole
  paragraphs. A part MUST NOT cross a heading unless the sections are very short, as in 010. The best
  size of a part is measured in research; a larger context window alone is no reason for larger parts.
- **FR-006**: Passages that say the same MUST be found by comparing parts of paragraphs, with or
  without headings.
- **FR-007**: The goal, next steps and main message MUST be judged once for the whole text, as in 010.
- **FR-008**: When a check had to divide a block that has no paragraphs, the result MUST say so, and
  the user's text MUST NOT be changed.

**Repair of raw text**

- **FR-009**: The repair MUST join lines that belong to one sentence or paragraph, join words split at
  line ends, take out page numbers and lines without words, and join paragraphs that these had
  interrupted. A picture caption in the middle of a sentence MUST be moved behind the paragraph it
  interrupts; this is always marked as doubtful. The repair MUST work for English, Russian and Chinese
  and without a model.
- **FR-010**: The repair MUST NOT change, add or remove any word, letter or punctuation mark besides the
  hyphens of split words, blank space, and the lines it lists as taken out. The order of the words MUST
  stay the same, except for moved captions.
- **FR-011**: Every change MUST be shown with its kind, its reason and its place in the original, and
  be marked as certain or doubtful. Users MUST be able to refuse single changes and kinds of changes.
- **FR-012**: The original file MUST NOT be changed unless the user explicitly chooses to replace it.
- **FR-013**: Texts of up to 100,000 characters MUST be accepted.
- **FR-014**: When the check meets a text that looks like raw OCR text, it MUST say so in one line and
  name the repair. It MUST NOT repair it unasked.

**Suggested breaks**

- **FR-015**: For a block without paragraphs, and for overlong paragraphs, the tool MUST propose places
  for new paragraphs, only between sentences, each with a reason in the user's terms, for example that
  a new topic starts and which words show it.
- **FR-016**: This MUST work without a model. Whether a model finds better places, and at what cost, is
  measured in research; it is offered only if it does, and only when the AI check is switched on.
- **FR-017**: Each proposal MUST be accepted or skipped alone; accepting all at once MUST be possible.
  Nothing is written without a confirmation.
- **FR-018**: The check MUST report an overlong paragraph in every supported language, without a model,
  and name a place where a new paragraph could start, unless it has fewer than four sentences. This
  extends the existing finding of 008 and MUST NOT add a second one: findings that were dismissed stay
  hidden, and it can be chosen and switched off alone. In every language the limit MUST be more than
  five sentences in an email, and more than 200 words (350 characters in Chinese) in any other text.
  Users MUST be able to change both limits for emails and for other texts; a limit they have already
  set MUST stay in force.

**Everywhere**

- **FR-019**: Structure, repair and breaks MUST be available in the command line, the API and MCP. The
  API changes only by additions; existing clients MUST work unchanged.
- **FR-020**: The check without a model MUST accept texts in every supported language. For other
  languages than English it MUST report only overlong paragraphs, and MUST say each time that style,
  spelling and grammar were not checked. The AI check of such texts MUST still be declined; the message
  MUST say what can be done with the text (check of paragraphs, structure, repair, breaks).
- **FR-021**: All privacy rules of 008 apply: texts, repairs and findings are not stored or logged.
- **FR-022**: The parts that divide, repair and propose breaks MUST each be usable and testable alone,
  and their language rules MUST be separate from their logic, so that a language can be added without
  changing it.

**More languages later**

- **FR-023**: The language of a paragraph MUST be recognised by its words, not only by its alphabet.
  A text in a language the tool has no rules for, for example Spanish, MUST NOT be treated as English;
  the message MUST name the languages that are supported.
- **FR-024**: Everything this feature knows about a language MUST be in one place of its own, and
  adding a language MUST need only that place and its registration. A language may support only some
  functions; the tool MUST then say which ones are missing. An automatic test MUST prove this with a
  small made-up language.

**Kinds of files**

- **FR-025**: Structure, check, repair and breaks MUST work with plain text, Markdown and Org files
  (`.org`). In Org files, headings, lists, tables, quotations, source and example blocks, properties,
  keywords and comments MUST be recognised; what is not running text MUST NOT be checked, joined or
  taken out, and MUST stay in saved files exactly as it was. The format MUST follow from the file name;
  where there is no file name, as in the API and MCP, users MUST be able to name it, and without a name
  everything works as before.

### Key Entities

- **Paragraph**: a logical block of sentences with its number, first words, place in the text, and
  heading if any. It comes from the text, or is only assumed for a check.
- **Part**: neighbouring paragraphs that are read together.
- **Repair**: one change to raw text: kind, reason, place in the original, certain or doubtful.
- **Break proposal**: a place between two sentences where a paragraph could start, with its reason.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: On the long evaluation reports without headings, the AI check finds at least as many
  missing parts and harsh sentences as with headings, and at least 70 % of the planted repeats, with
  no more than one false repeat per three texts.
- **SC-002**: With headings, no figure of the evaluation of 010 gets worse by more than one finding.
- **SC-003**: In the damaged test texts, at least 98 % of the split words and 95 % of the broken lines
  are put together correctly, separately for English and Russian, and no word of the text is lost.
- **SC-004**: At least 95 % of the page numbers and noise lines are taken out, and at most 1 in 200
  lines of real text is taken for noise.
- **SC-005**: At least 90 % of the paragraphs in the repaired test texts start where they start in the
  originals, where blank lines or indents survived the OCR. Where both are lost, some starts cannot be
  seen (12–16 % in research); that share is measured and reported, without a target.
- **SC-006**: When the paragraph breaks are taken out of a text, at least 35 % of the proposed breaks
  are exactly at an original one, and at least 1.4 times as many as with the same number of evenly
  spaced breaks, separately for English, Russian and Chinese.
- **SC-007**: In the maintainer's OCR text, at most 5 % of the paragraphs start in the middle of a
  sentence (15 % with the simple rules tried before this spec).
- **SC-008**: Structure, repair and proposals without a model take under 2 seconds for 100,000
  characters on the reference laptop.
- **SC-009**: At most 1 in 10 complete, well-divided work texts (emails, reports, notes) gets a finding
  about an overlong paragraph, separately for English, Russian and Chinese.
- **SC-010**: The recorded clients of earlier versions work unchanged.
- **SC-011**: The made-up test language is divided, repaired and given break proposals with no change
  outside its own place and its registration.
- **SC-012**: Of short made paragraphs in English and in Spanish, French and German, at least 95 % are
  recognised correctly as English or as not supported.
- **SC-013**: The same text as Markdown and as an Org file has the same paragraphs, headings and
  findings, and saving an accepted break or a repair changes no table, source block, property, keyword
  or comment of the Org file.

## Assumptions

- Input is plain text, Markdown or Org. Reading images or PDF files, and running OCR, stay outside.
- Org support means reading its usual marks correctly. Links and emphasis are treated as in Markdown;
  Org functions such as agenda, export or running source blocks are not part of it.
- The OCR text was made line by line, as the maintainer's tool does. Layout information is not used.
- FR-024 covers what this feature adds. The style rules of 008 keep their English parts; they are
  changed only when another language gets a style check.
- Apart from overlong paragraphs, the writing check stays English. Until now it refused other languages
  with an error; for Russian and Chinese a result now takes its place. Spelling and grammar for these
  two are proposed as feature 012, including misread letters. A first look on 2026-12-24 with the recommended model was
  promising: of 15 Russian sentences with errors 11 came back fully right, of 8 Chinese ones 6, and 1
  of 17 correct sentences was changed. These were short made sentences, some with OCR damage.
- For Chinese, repair means joining lines and removing page numbers. The maintainer has no Chinese OCR
  text, so there is no target for it before one exists; made samples are tested.
- The limit of five sentences comes from the maintainer's notes and is for emails. For other texts there
  is no single rule; most guides advise 100 to 200 words (research R6). What is an email is decided as in
  008: a subject line at the start, the chosen goal, or the user's own choice. The Russian and Chinese work texts for
  SC-009 are written for this feature.
- Test texts for repair are made by damaging texts of this project in the ways the OCR text shows, so
  the right answer is known. A translation of the book is no test text: it would have no known errors,
  and it would depend on the book's rights.
- Keeping versions of a text and saved results is a later feature; here the user saves a new file.
- The targets in SC-001 to SC-009 and SC-012 were checked in research on 2026-12-26 with a prototype;
  SC-005, SC-006 and SC-009 were changed after it. The finished feature is measured again. SC-007 was
  nearly reached (5.7 %).
