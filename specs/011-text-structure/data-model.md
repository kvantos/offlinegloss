# Data Model: Text Structure

Additions to the data models of [008](../008-writing-assistant/data-model.md) and
[010](../010-long-texts/data-model.md). Wire shapes: [contracts/](contracts/http-api.md). Decisions:
[research.md](research.md). Nothing here is stored (FR-021). Positions on the wire are characters
(Unicode code points) of the text that was sent; inside core they are byte ranges.

## 1. Limits

| Name | Value | Meaning |
|---|---|---|
| `MAX_CHARS` | 100,000 | every function of this feature (FR-013); unchanged for the check |
| `PARAGRAPH_SENTENCES` | email 5, document 0 | the existing setting `write.<profile>.paragraph_sentences`; 0 = no limit, which is new; now for all languages (R6) |
| `PARAGRAPH_WORDS` | email 0, document 200 | new setting `write.<profile>.paragraph_words`, 0 or 20–2,000; 0 = no limit (R6) |
| `CHARS_PER_WORD` | 1.75 | Chinese: characters counted as one word, so that 200 words are 350 characters (R6) |
| `SPLIT_SENTENCES` | 5 | aim of break proposals in a solid block: ⌈n / 5⌉ − 1 breaks for n sentences (R5) |
| `BREAK_WINDOW` | 4 | sentences compared on each side of a possible break (R5) |
| `MIN_SIDE` | 2 | fewest sentences of a new paragraph: before the first and after the last break, and between two |
| `SOLID_SENTENCES` | 10 | a block with more sentences, and over 200 words, is divided for the check (`assumed`) |
| `SHORT_LINE` | 0.9 | a line shorter than this share of the usual width can end a paragraph (R2) |
| `GROUP_CHARS` | 600 | neighbouring paragraphs compared as one when looking for repeats without headings (R8) |
| `KNOWN_SHARE` | 0.2 | share of common words from which Latin text is English (R7) |

## 2. Language (`structure::lang`)

Everything this feature knows about a language is one `Language` value; the functions get a list of
them (`Languages`). `Languages::builtin()` holds English, Russian and Chinese. Tests pass a list with
a made-up language (SC-011). Not a plug-in: languages are compiled in.

| Field | Rules |
|---|---|
| `code`, `name` | `en`, `English`; unique |
| `script` | Latin, Cyrillic or Han; which letters are looked at |
| `other_letters` | letters that rule the language out, e.g. `і ї є ґ` for Russian |
| `common_words` | for recognition and for leaving out words that say nothing about the topic |
| `common_share` | smallest share of common words; absent: the script decides |
| `end_marks`, `space_between_sentences`, `space_between_lines` | Chinese has none of both |
| `abbreviations`, `abbreviations_mid` | as in 008: never end a sentence / end it before a capital |
| `tight_end_marks` | end marks that need no space after them: `。！？` |
| `wrapped_line` | a line this long was wrapped at a margin (45 characters; Chinese 15); shorter ones end on purpose, as in an address |
| `after_initial` | words that begin a sentence after one capital letter and a period: "building B. The" |
| `not_initials` | capital letters that are words: `I`, `Я` |
| `lower_goes_on`, `speech_dash` | Russian: a lower case letter after a period, and a dash with one after direct speech, go on with the sentence |
| `hyphen_starts`, `hyphen_ends`, `hyphen_pairs` | beginnings and endings that keep a hyphen at a line end (`well-`, `-то`, `по-…ски`), when the other half is a word |
| `caption_words` | `Рис.`, `Fig.`, `图` |
| `empty_words` | words, or single characters in Chinese, that are never named in the reason of a break; they do not tell the language |
| `topic_unit` | word stem (en: endings, ru: first five letters) or pairs of characters (zh) |
| `supports` | set of `sentences`, `repair`, `breaks`, `long_paragraph`; what is missing is named to the user |

**Recognition** of a paragraph: the script with the most letters; then `other_letters`; then
`common_share`. Fewer than 5 words: the script decides. A paragraph below the share takes the
language of the whole text when that is a language of the same script. Result: a language or *not
supported* (FR-023).

## 3. Format (`structure::format`)

`Format = plain | markdown | org`. From the file name (`.md`, `.markdown`, `.org`), or named by the
user; without either it is `markdown`, which is how every text was read until now.

Each line gets one role; everything after this step works on roles, not on marks:

| Role | Markdown and plain | Org |
|---|---|---|
| heading | `#…`; a short line of its own (as in 008) | `*…` + space at the line start, without TODO word and tags |
| list item | `-`, `*`, `+`, `•`, `1.`, `a)` | `-`, `+`, `1.`, `1)`, indented `*` |
| quotation | `>` | `#+BEGIN_QUOTE … #+END_QUOTE` |
| fixed (never checked, joined or removed) | code fences, tables | `#+BEGIN_SRC/EXAMPLE/…`, `: ` lines, tables, `:DRAWER: … :END:`, `#+KEYWORD:`, `# ` comments, planning lines |
| text | everything else | everything else |

## 4. Paragraph

| Field | Rules |
|---|---|
| `number` | 1… in text order. Paragraphs, whole lists and quotations count; headings, fixed blocks, and an email's subject, greeting, closing and signature do not |
| `kind` | `paragraph`, `list`, `quotation` |
| `start`, `end`, `chars`, `sentences` | place and size |
| `first_words` | up to 8 words, or 16 characters in Chinese |
| `heading` | the nearest heading above; absent without one |
| `lang` | code, or `null` for not supported |
| `assumed` | true when the border comes from changes in words, not from the text (FR-001) |

The paragraphs of a solid block (see `SOLID_SENTENCES`) are its break proposals taken as borders.
Numbers do not depend on `--intent` or `--profile`: a text that begins with `Subject:` or a greeting
is numbered as an email. They are the same in `text structure`, `--paragraph`, findings and breaks of the same text.

**ParagraphChoice**: `7` or `3-5`; several allowed. An unknown number or an empty range is
`invalid_input` with the number of paragraphs; nothing runs. It cannot be combined with sections.

## 5. Repair

**Change**

| Field | Rules |
|---|---|
| `id` | `c1`… in text order; the same for the same text |
| `kind` | `join_lines`, `join_word`, `keep_hyphen`, `page_number`, `noise`, `move_caption` |
| `certain` | false: marked as doubtful |
| `line` | number of the line in the original, from 1 |
| `before`, `after` | the words concerned; `after` is empty for lines taken out |
| `reason` | one sentence |

**DoubtfulLine**: `line`, `text`, `kind` (`noise`, `columns`), `reason`: may be noise (US2.4), or two
columns side by side (edge cases); it stays in the text.

**RepairResult**: `text`, `lang`, `counts` per kind, `changes`, `doubtful_lines`, `nothing_to_do`.

Rules:

- The result is built from the original and the changes that are not refused, so refusing one gives
  the same text as if it had never been proposed.
- Letters, digits and punctuation of the result are those of the original, minus line-end hyphens
  and the lines taken out (FR-010). A test compares them for every text it repairs.
- `move_caption` moves whole lines behind the paragraph they interrupt; always doubtful.
- Fixed blocks, headings and lists are copied byte for byte.
- Repairing a repaired text changes nothing.
- A join over a page number, noise or a caption that is refused cannot be done and is left out too.
- A blank line is put between two paragraphs when one of them was joined from several lines. It is not
  a change of its own. Verses, lists and lines of an address get none.
- Only in a text that looks raw is a short line with letters or figures noise. Elsewhere it is doubtful
  and stays on a line of its own.

**Looks raw** (FR-014), looking only at text lines, at least 8 of them: 3 % or more end in a split
word, or two page numbers follow each other, or 3 % or more are page
numbers or marks without a letter (R4). A single such line says nothing.

## 6. Break proposal

| Field | Rules |
|---|---|
| `id` | `b1`… in text order |
| `paragraph` | the paragraph it divides; among assumed paragraphs, the one that ends there |
| `at` | start of the sentence that would begin a paragraph; always a sentence start |
| `quote` | the first words of that sentence, up to 6, or 12 characters in Chinese |
| `before`, `after` | up to 3 topic words that come more than once in the paragraph before the break and not in the one after it, or the other way round; may be empty |
| `reason` | made from them: `The text turns from “lens, focus” to “developer, bath”.` With words on one side only: `Here the text turns to “…”.` or `Up to here the text is about “…”.` Without any: `The sentences before and after it share few words.` |

An overlong paragraph gets as many breaks as its limit needs: ⌈size / limit⌉ − 1 with `size` in
sentences or words, whichever limit it passes, and at least one. If `MIN_SIDE` leaves no place, because
the paragraph has fewer than four sentences, the finding has no break and says only that it is too long.
A part that is still solid or too long gets one more break, as long as it has four sentences. So nothing
is proposed again after all breaks are accepted, and the assumed paragraphs are then the real ones.

No break is proposed where the new line would be a list item or a heading ("1. The …").

The limit of `text breaks` is that of an email if the text begins with `Subject:`, else of a document
(§1); from US4 on, the user's settings.

Accepting puts a blank line in place of the white space before `at` and changes nothing else. In a
line-wrapped paragraph the rest of the line starts the new one.

## 7. The check

- `CheckRequest` gains `format?` and `paragraphs?`; `Finding` gains `paragraph?`, `heading?` and
  `breaks?`; `Summary` gains `lang?`, `assumed_paragraphs?` and `looks_raw?`. All are left out when
  empty.
- The existing finding `long_paragraph` keeps its category `long_sentence`, its rule name and its
  place, so dismissed findings stay hidden. New: it carries `breaks` and exists in Russian and
  Chinese. `long_paragraph` can also be named alone in `--only` and `write.off`.
- It is reported when a paragraph passes one of the two limits of its profile (§1); passing both gives
  one finding. The reason names the limit that was passed: sentences as today, or words (characters in
  Chinese). A `paragraph_sentences` the user has set for documents stays in force beside the word limit.
- `breaks` holds at most three, the best one first, each with `at` (characters), `quote` and `reason`. After
  one is accepted, the review checks again and asks about a part that is still too long.
- The settings decide what is too long in the check and in `text breaks`. The assumed paragraphs of a
  solid block (§4) always use the usual limits, so that paragraph numbers are the same on every machine.
- `summary.off` in JSON leaves out `long_paragraph`: clients before 011 cannot read a list with a name
  they do not know. People see it in the summary line.
- For Russian and Chinese, `summary.not_run` lists the other checks with the reason `language`.
- `NotRead` and the progress of a check gain `paragraph?`, where the text is read by paragraph.
- `MainMessage` gains `uncertain?`: true in a long text without headings (R8).
- `summary.grade` stays a number for old clients and is 0 there; it is not shown to people.

## 8. Errors

| Case | Code | Message |
|---|---|---|
| language not supported | `invalid_input` | `this text seems to be in a language that is not supported; supported are English, Russian and Chinese` |
| AI check of Russian or Chinese | `invalid_input` | `the AI check reads English texts; for this text there are: write check without --ai, text structure, text repair, text breaks` |
| unknown paragraph | `invalid_input` | `there is no paragraph 12; the text has 9` |
| unknown format | `invalid_input` | `unknown format 'x' (known: plain, markdown, org)` |
