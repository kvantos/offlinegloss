# Research: Text Structure

Decisions for [plan.md](plan.md), measured on 2026-12-26 on the reference laptop with a throwaway
prototype outside the repository. Model: Gemma 4 E2B (Q4_K_M), own engine, context 4,096.

## M1. Material

| Material | Used for |
|---|---|
| Encyclopedia articles, plain text with their paragraphs: 11 English, 11 Russian, 12 Chinese; 4 Spanish, 4 French, 2 German | repair, breaks, lengths, recognition. Downloaded for measuring, not part of the repository |
| The same texts damaged by a program: wrapped at 38–90 characters (Chinese 18–36), words split by hyphens, a page number every 38 lines, scraps of characters, blank lines at random places | repair, where the right answer is known |
| The maintainer's OCR book, 81,366 characters | repair, by looking at the result; it stays on the maintainer's computer |
| The six long reports of 010, 13,000–24,000 characters, with and without headings | parts and repeats |

The rules were improved on the first 60 paragraphs of every article. The next 60, with other widths,
other scraps and other seeds, were measured once at the end ("new" below).

## R1. Repair without a model reaches the targets

| Measure (target) | English | English, new | Russian | Russian, new | Chinese | Chinese, new |
|---|---|---|---|---|---|---|
| split words put together (98 %) | 99.5 % | 99.2 % | 99.1 % | 98.9 % | — | — |
| broken lines joined (95 %) | 99.8 % | 99.5 % | 99.7 % | 99.7 % | 99.9 % | 99.9 % |
| page numbers and noise taken out (95 %) | 98.3 % | 97.5 % | 96.8 % | 95.1 % | 100 % | 100 % |
| lines of text taken for noise (0.5 %) | 0.05 % | 0.03 % | 0.14 % | 0.23 % | 0.07 % | 0 % |
| paragraphs that start right (90 %) | 98.3 % | 96.6 % | 97.8 % | 97.8 % | 99.5 % | 99.5 % |
| the same when no blank lines are left | 88.7 % found | 87.8 % | 87.8 % | 87.5 % | 88.4 % | 84.4 % |

Sizes: 4,231 and 1,652 split words in English, 4,440 and 2,972 in Russian.

- **Decision**: fixed rules, no model.
- **Limit**: when the OCR lost blank lines *and* indents, a paragraph whose last line is full cannot
  be seen. About one start in eight is then missing; such long paragraphs get break proposals (US3).
- **Alternative**: repair by the model. It would change words (FR-010 forbids it) and take minutes.

## R2. Rules for lines

- **Decision**: a line goes on with the next one unless: a blank line follows a finished sentence; or
  the line ends a sentence and is shorter than 0.9 of the usual width near it; or the next line is a
  heading, a list item or dialogue, or is indented after a finished sentence. After a blank line, a
  page number or noise, a line that starts in lower case goes on with the unfinished one before it.
- **Rationale**: 0.8 of the width finds 79 % of the starts without blank lines, 0.9 finds 89 %; 0.95
  finds 93 % but cuts more real paragraphs in two.
- **Noise**: a line without any word of 4 letters or common word. A line that ends the sentence before
  it ("ния).", "的。") is always text. In between, the line stays and is marked doubtful.
- When nearly every line is followed by a blank one, blank lines mean nothing.

## R3. Hyphens at line ends

- **Decision**, in this order: the spelling found elsewhere in the text; the installed dictionaries, if
  any; the hyphen rules of the language; else join. If both spellings are words, the change is doubtful.
- **Rationale**: words that keep their hyphen are right in 82 % (English) and 90 % (Russian) of the
  cases with dictionaries, and in only 60 % and 36 % without. They are rare: 1 in 25 in English, 1 in
  60 in Russian. Split words are right in 98–99 % either way, so dictionaries stay optional.

## R4. Captions, and recognising raw text

In the OCR book, 7 % of the paragraphs start in the middle of a sentence with the rules of R2. Many of
them are cut by a picture caption.

- **Decision**: a caption (`Рис. 26. …`) between two halves of a sentence is moved behind the
  paragraph it interrupts. This happened 11 times; every caption that was moved is one. It is always
  marked doubtful and can be refused.
- **Result**: 19 of 333 paragraphs (5.7 %) start wrong. One of them is a command line at the top of the
  file. Several others lie on pages where the scan itself is damaged. SC-007 (5 %) is nearly reached.
- **Recognising raw text** (FR-014): the rule of data-model §5 finds all 44 damaged English and Russian
  texts and 22 of 24 Chinese ones, and wrongly names 2 of 103 good files.

## R5. Breaks from changes in words

For every place between two sentences, the words of the four sentences before and after it are compared;
rare words count more. The places where they differ most, compared with their surroundings, are proposed.
Three or more paragraphs were merged into one block, and the original breaks had to be found again:

| Breaks proposed | English | Russian | Chinese |
|---|---|---|---|
| exactly at an original break | **42 %** | **42 %** | **56 %** |
| the same number of breaks, evenly spaced | 25 % | 27 % | 33 % |
| within one sentence of an original one | 75 % | 75 % | 84 % |
| evenly spaced, within one sentence | 63–71 % | 69–73 % | 71–75 % |

- **The first SC-006 proved nothing**: evenly spaced breaks reach its 60 % within one sentence too,
  because the original paragraphs have only about three sentences. Since 2026-12-27 it counts exact hits
  against even spacing: at least 35 %, and 1.4 times as many.
- When two paragraphs about different things are joined, the best break is within one sentence of the
  join in 84–100 % of the cases.
- **Tried without gain**: extra points for words such as "However" and "Кроме того", fewer for "This"
  and "Он"; three or six sentences instead of four. Left out.

**Does a model find better places?** (FR-016) The same 34 blocks of five paragraphs, 11 to 24 sentences
each, in all three languages:

| | Breaks | Exactly at an original break | Seconds per block |
|---|---|---|---|
| words, 5 sentences per paragraph | 99 | 47 % | under 0.1 |
| model, asked for the first sentences | 312 | 25 % | 15 |
| model, asked to group and name the topics | 155 | 44 % | 21 |
| words, as many breaks as in the row above | 154 | 40 % | under 0.1 |
| only where words and the second way agree | 59 | 64 % | 21 |

- **Decision**: no model for breaks. At the same number of breaks it is only 4 points better, proposes
  more breaks than wanted, and takes 21 seconds per block. FR-016 allows it only if it is better.
- **Kept for later**: where both agree, the place is good more often. That could serve a later feature.

## R6. When a paragraph is too long

The spec missed that 008 already has this finding: `long_paragraph`, over 5 sentences, from the
maintainer's notes ("a paragraph > 5 sentences"), with the setting
`write.<profile>.paragraph_sentences`. How often limits are passed:

| Limit | English articles | Russian | Chinese |
|---|---|---|---|
| more than 5 sentences: share of paragraphs | 18 % | 14 % | 9 % |
| … share of texts with one or more | 82 % | 90 % | 70 % |
| 230 words, 210 words, 420 characters: share of texts | 7 % | 7 % | 8 % |

(A text here is about 700 words or 1,200 characters.) In the project's own 1,006 paragraphs of emails and
reports, one has more than 5 sentences.

**Changed on 2026-12-27**: the maintainer pointed out that five sentences is a rule for emails, and that
other texts should follow the usual advice. Guides for reports and research texts mostly advise 100 to
200 words ([Trent University](https://www.trentu.ca/academicskills/node/5285),
[LSE](https://blogs.lse.ac.uk/writingforresearch/2017/07/17/how-to-write-paragraphs-in-research-texts-artic&),
which divides above 250). A few go higher
([Hull](https://libguides.hull.ac.uk/writing/paras): 200–300). For Chinese, a common guide for technical
texts gives at most seven lines
([document-style-guide](https://github.com/ruanyf/document-style-guide/blob/master/docs/paragraph.md)),
roughly 280 characters. Russian sources agree on no figure; 100–200 words is named there too.

Measured on all paragraphs of the articles (850, 1,044 and 610):

| Limit | English: paragraphs / texts | Russian: paragraphs / texts | Limit | Chinese: paragraphs / texts |
|---|---|---|---|---|
| 150 words | 8.0 % / 51 % | 2.7 % / 34 % | 300 characters | 1.6 % / 20 % |
| **200 words** | **1.8 % / 14 %** | **0.8 % / 12 %** | **350 characters** | **1.1 % / 15 %** |
| 250 words | 0.5 % / 4 % | 0.2 % / 3 % | 400 characters | 0.7 % / 10 % |

- **Decision**: one finding with two limits. Emails: more than 5 sentences. Other texts: more than 200
  words, in Chinese 350 characters, which is passed about as often. Both can be set for each kind of text.
- **Rationale**: 200 is the upper end of the usual advice, and it is passed rarely even in encyclopedias.
- **Consequence**: English documents lose the findings for paragraphs of six or more short sentences. An
  email without a subject line counts as a document unless the user names the kind of text, as in 008.
- SC-009 is measured on work texts. For Russian and Chinese these must be written for the evaluation set.
- **Alternatives**: five sentences everywhere (82, 90 and 70 % of the encyclopedia texts get a finding);
  250 words (reports only extreme cases).

## R7. Recognising the language by its words

Share of paragraphs taken for English when at least 20 % of the words are common English words:

| | 1 sentence | 2 sentences | 3 sentences |
|---|---|---|---|
| English | 97.7 % | 98.4 % | 97.6 % |
| Spanish | 0.3 % | 0 % | 0.8 % |
| French | 0.4 % | 0.6 % | 0 % |
| German | 1.0 % | 0 % | 0 % |

Of 623 paragraphs of emails and reports 99.8 % are recognised. Between 125 and 829 paragraphs per cell.

- **Decision**: this rule for Latin text of 5 words or more; no lists of other languages are needed.
  SC-012 is reached. The few English paragraphs below the limit are lists of names and sources; they
  take the language of the whole text.
- **Russian**: common words are too rare for such a limit (25 % on average). Letters decide: 90 % of
  Ukrainian paragraphs have і, ї, є or ґ, and no Russian one has. Bulgarian stays a known limit.

## R8. Parts and repeats without headings

The six long reports, with the same check as today. "Groups" are neighbouring paragraphs up to 600
characters together; "numbered" means that each paragraph gets a line such as `## Part 7` in the text the
model sees.

| | With headings | Without: single paragraphs, numbered | Without: groups, numbered |
|---|---|---|---|
| planted repeats found | 7 of 7 | 7 of 7 | **7 of 7** |
| false repeats in six texts | 0 | 2 | **0** |
| harsh sentences found | 7 of 7 | 7 of 7 | as for single paragraphs |

| How the opening and the ending are given to the model | Missing parts found | Falsely missing |
|---|---|---|
| with their headings | 5 of 6 | 0 |
| no headings, nothing added | 4 of 6 | 2 |
| no headings, labels "Beginning of the text" and "End of the text" | 2 of 6 | 1 |
| no headings, paragraphs numbered | **6 of 6** | 1 |

- **Decision**: repeats compare groups of up to 600 characters, with the limits of 010 (a quarter of the
  words, or three figures). Tone parts are whole paragraphs up to 2,000 characters, as today; larger
  parts were already worse in 010. In what the model reads, paragraphs without a heading are numbered.
- **SC-001 is reached**, but the samples are small: one text more or less changes the picture.
- **Limit found**: in the three reports where the main message comes only at the end, the model names a
  wrong or no sentence once the heading "Summary" is gone, in every way tried. With headings it is
  right in all three. The check must therefore show the main message of a text without headings as
  uncertain, and the evaluation measures it separately.
- Time does not change: 265–489 s per report without grammar.

## R9. Sentences

- **Decision**: today's English rules move as they are. Russian gets its own abbreviations and initials
  ("т. е.", "рис. 22", "А. С. Пушкин"), Chinese ends at 。！？ without a space.
- 16 of 18 made cases were right. The two others give rules: a dash after direct speech does not start a
  sentence («Пора!» — сказал он), and an initial can stand at the start of the text.
- In 3,473 Russian sentences, what looks wrong is nearly all in lists of sources; in 1,674 Chinese
  ones 5 look wrong.

## R10. Files, speed

- **Org**: read by line marks (data-model §3), about ten of them. No parser library: only the role
  of each line is needed, and the text between the marks must stay byte for byte.
- **Format**: the file name decides. Guessing from the content was rejected, because `*` and `#` mean
  different things in the two formats and a wrong guess would check comments and hide headings.
- **Speed**: the prototype repairs 100,000 characters in 0.1 s and proposes breaks in 0.1 s (SC-008).

## E1. Story 1 with the model (T030, 2026-12-27)

`eval` part "long without headings": the six long reports, headings taken out by the program, Gemma 4
E2B, 4 threads, the reference laptop. Grammar is left out, because the sentences are the same.

| | With headings | Without, first run | Without, final | Target |
|---|---|---|---|---|
| Planted repeats found | 7 of 7 | 7 of 7 | **7 of 7** | at least 70 % (SC-001): met |
| False repeats in six texts | 0 | 0 | **0** | at most 2 (SC-001): met |
| Harsh sentences found | 7 of 7 | 6 of 7 | **7 of 7** | as with headings (SC-001): met |
| Missing parts found | 5 of 6 | 5 of 6 | **6 of 6** | as with headings (SC-001): met |
| Falsely missing parts | 0 | 1 | **0** | — |
| Main message called early or late rightly | 6 of 6 | 4 of 6 | 4 of 5, one not found | shown as uncertain (R8) |
| Late main messages found | 3 of 3 | 1 of 3 | 1 of 3 | — |
| Median time per report | | 380 s | 380 s | — |

- **With headings nothing was run again**: all 48 evaluation texts, the six long ones included, send
  exactly the requests of the version before 011 (compared by a checksum over every request). The
  figures of 010 (F5) hold, so SC-002 is met.
- **Between the two runs** two things changed. The paragraph numbers now count for the size of a part
  (2,000 characters), as in the prototype of R8. And a quote whose first 8 words or more are in the
  text counts as a part, because the model joined two sentences of the next steps with a comma.
- **The second change was made after seeing its miss in these texts**, and the samples are small. One
  sentence more or less changes the picture.
- **The late main message is not solved.** The one that counts as found is at a late place, but it is
  not the main message of its text. The words "uncertain: the text has no headings" stay needed.
- **Limit**: neighbouring short paragraphs are compared as one group of up to 600 characters, so a
  repeat inside one group is not looked for.

## E2. Story 2: the repair (T043, 2026-12-27)

The rules of the prototype (R1 to R4), written in Rust, on the damaged texts of R1. The second column of
each language has texts and noise that were not used while the rules were made.

| Measure (target) | English | English, new | Russian | Russian, new | Chinese | Chinese, new |
|---|---|---|---|---|---|---|
| split words put together (98 %) | 99.8 % | 99.8 % | 99.5 % | 99.8 % | — | — |
| broken lines joined (95 %) | 99.8 % | 99.4 % | 99.7 % | 99.4 % | 99.5 % | 99.7 % |
| page numbers and noise taken out (95 %) | 98.3 % | 97.5 % | 96.8 % | 95.2 % | 98.0 % | 100 % |
| lines of text taken for noise (0.5 %) | 0 % | 0 % | 0.02 % | 0.03 % | 0.02 % | 0 % |
| paragraphs that start right (90 %) | 98.4 % | 95.5 % | 97.9 % | 96.2 % | 98.1 % | 99.0 % |
| starts found when no blank lines are left | 88.9 % | 88.0 % | 88.2 % | 87.8 % | 88.6 % | 84.4 % |

- SC-003, SC-004 and SC-005 are met. The permanent tests measure the same on texts written for this
  project (`structure_repair.rs`), also with indents instead of blank lines.
- **Words that keep their hyphen** are right in 42–53 % of the cases without dictionaries and in 64–92 %
  with them. They are rare (1 in 25 to 1 in 80). Without a dictionary "yellow- / eyed" becomes one word
  when the text has it nowhere else.
- In all 167 texts a second repair found nothing, and refusing every kind gave the original back.
- **Speed**: 0.3 s for the whole command on 81,000 characters, dictionaries included (SC-008).
- **Good Markdown files**: the 55 files of `specs/`, `docs/` and `README.md` lose no letter and no mark;
  only wrapped lines are joined.
- **Looks raw** (FR-014) is true for all damaged English and Russian texts and 32 of 36 Chinese ones.

**The maintainer's OCR book** (on this computer only): 971 lines joined, 285 split words joined, 11 joined
at their hyphens, 24 page numbers and 66 noise lines taken out, 12 captions moved; 26 changes and 50
lines are doubtful. **17 of 326 paragraphs (5.2 %) start in the middle of a sentence**; the target is 5 %
(SC-007). One of the 17 is a command line at the top of the file, which is no part of the book; without
it, it is 16 of 325 (4.9 %). At most of the others the scan itself lost lines or letters.

Three rules were added after looking at the book, all about captions and not about this book: a full
unfinished line of a caption goes on in the next line; scraps beside a caption move with it; a mark
right after a hyphen ("foto-:") ends nothing. They changed nothing in the damaged texts above.

**Changed from R2 and R3**: the end mark alone on a line is text; a line with several figures is doubtful
and stays; `из-` no longer keeps its hyphen by itself ("известный"); endings such as `-то` and `-ка`
only after a whole word.

## E3. Story 3: breaks (T044 to T050, 2026-12-27)

The method of R5 in Rust. In the program only solid and overlong paragraphs get breaks.

| | English | Russian | Chinese |
|---|---|---|---|
| articles of R5: exactly at an original break (35 %) | 41 % | 47 % | 54 % |
| the same number, evenly spaced | 24 % | 28 % | 36 % |
| how many times as many (1.4) | 1.7 | 1.7 | 1.5 |
| breaks proposed | 829 | 719 | 459 |
| work texts of the permanent test | 59 % (33 % evenly spaced) | 68 % (17 %) | 75 % (20 %) |

- SC-006 is met. The English work texts are the reports of the evaluation set. The Russian and the
  Chinese one were written for this test, with clear topics; the articles are the stricter measure.
- **Limit: stories.** In the texts of story 2, which tell about different things and hardly repeat a
  word, only 23 to 28 % of the breaks are exact. Their paragraphs are all about equally long, so evenly
  spaced breaks reach 14 to 78 % there. They are no measure for SC-006, but show where the proposals are weak.
- **Tried without gain** (all three kinds of texts): even lengths as a second aim, words such as "However".
  Each gained in some texts and lost in others.
- After all breaks are saved, nothing is proposed again in any of the 430 joined articles, and the
  paragraphs are the assumed ones (in one list of sources, two sentence borders inside them differ).
- **Reasons**: 73 % name words on both sides, 25 % on one side, 2 % none. Chinese pieces of words cannot
  always be avoided without a dictionary.
- **Speed**: 95,000 characters in one block in 0.1 s, in Chinese 0.4 s (SC-008).
- What the model reads for the evaluation texts is unchanged: none of them has a solid block.

**Found on the way**: a Chinese line without an end mark was a heading whatever its length, because its
words cannot be counted by spaces. Now two characters count as one word.

## E4. Story 4: too long paragraphs (T051 to T058, 2026-12-27)

| Complete, well-divided texts with a finding (at most 1 in 10) | English | Russian | Chinese |
|---|---|---|---|
| emails, reports, notes | 0 of 19 | 0 of 20 | 0 of 20 |

- SC-009 is met. The English texts are the complete ones of the evaluation set. **Limit:** the Russian and
  Chinese ones (10 emails, 5 reports, 5 notes each) were written for this test by the same author as the
  rule, so they show that usual texts are left alone, not how often other people's texts are reported.
  Their longest document paragraph has 82 words, or 140 characters in Chinese, far below the limit.
- **Ties**: where the words tell nothing, the earliest sentence was chosen, which cut 12 equal
  sentences into 5 parts instead of 3. Now the most even place is chosen. The articles of E3 give the same
  figures as before.
- What the model reads is unchanged.
- A Russian or Chinese email needs `--profile email`, unless its first line is `Subject: …`: the program
  does not know `Тема:` or `主题：`.

## E5. API and MCP (T059 to T068, 2026-12-27)

- The three paths and tools answer while the model works. The examples in `docs/api.md` have the exact
  answers of a running server.
- **Found on the way: body limit.** 256 KiB held 100,000 English characters, but not 100,000 Chinese ones, and
  about 43,000 Russian ones from a client that escapes letters. Now 1 MiB.
- **Found on the way: speed.** The search for breaks grew with the square of the number of sentences:
  1.8 s for 10,000 tiny Chinese sentences in one block. Now 0.13 s, and 18,000 take 0.26 s. The 5,731
  proposals in 1,538 texts are identical. The repair has no such case: at most 0.07 s for 96,000
  characters of the kinds tried.

## E6. Final measurements (T069 to T072, 2026-12-28)

From the permanent tests, on texts written for this project; the larger independent texts are in E2 to
E4. Figures are for English / Russian / Chinese:

| Criterion | Target | Measured |
|---|---|---|
| SC-003 split words | 98 % | 99.7 / 99.8 / — % |
| SC-003 broken lines | 95 % | 99.8 / 99.9 / 99.0 % |
| SC-004 page numbers and noise taken out | 95 % | 99.1 / 98.9 / 98.1 % |
| SC-004 text taken for noise | at most 0.5 % | 0 % in each |
| SC-005 paragraphs that start right | 90 % | 98.6 / 99.3 / 96.3 % |
| SC-005 starts found with blank lines and indents lost | reported only | 87.8 / 95.8 / 86.7 % |
| SC-006 breaks exactly at an original one | 35 % | 58.7 / 68.1 / 74.7 % |
| SC-006 the same number, evenly spaced | 1.4 times as many | 32.8 / 16.9 / 19.6 % |
| SC-007 the maintainer's OCR book | at most 5 % | 5.2 %, or 4.9 % without the command line in the file |
| SC-008 100,000 characters, each step | under 2 s | at most 0.32 s |
| SC-009 good texts with a paragraph finding | at most 1 in 10 | 0 of 19 / 0 of 20 / 0 of 20 |

SC-010 to SC-013 are pass or fail and are tested. SC-001 and SC-002: E1.

**Found by trying every sentence of the documentation**, and corrected:

- **Columns side by side** were joined line by line, as a certain change, against the edge cases of the
  spec. Neighbouring lines with a wide gap at the same place now stay as they are and are listed as
  doubtful (`kind: columns`). 237 texts, the OCR book included, give the same result as before; the 14
  others are files with code or tables that the test had wrapped by force. Columns with one space
  between them cannot be seen.
- **An email of one long paragraph** got no finding with `--only long_paragraph`: the finding about the
  whole body replaces it, also when that check did not run. Now only when it is reported.

**With the model again** (T071): the six reports without headings, same model, settings and laptop as
the final run of E1. All 146 answers are word for word the same, so the figures of E1 hold for the
finished feature: 7 of 7 repeats, no false one, 7 of 7 harsh sentences, 6 of 6 missing parts, and 1 of 3
late main messages. For the 48 texts with headings the requests are still those of the version before
011 (SC-002). The two corrections above came after this program was built; the requests for both sets of
texts are the same before and after them.
