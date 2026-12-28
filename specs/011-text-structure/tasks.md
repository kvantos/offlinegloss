---

description: "Task list for feature 011 — Text Structure"
---

# Tasks: Text Structure — Paragraphs, Raw OCR Text and Suggested Breaks

**Input**: Design documents from `specs/011-text-structure/`

**Prerequisites**: [plan.md](plan.md), [spec.md](spec.md), [research.md](research.md),
[data-model.md](data-model.md), [contracts/cli.md](contracts/cli.md),
[contracts/http-api.md](contracts/http-api.md), [contracts/mcp-tools.md](contracts/mcp-tools.md),
[quickstart.md](quickstart.md)

**Tests**: INCLUDED. Constitution V: no model, no network and no book text in CI; model answers are
scripted (`ScriptedEngine`). Write each story's tests first and confirm they fail.

**Organization**: by user story, in priority order. API and MCP come after the stories in one phase, as
agreed in plan.md, because they pass on the same core functions.

**Citations**: `data-model.md §1 NAME` = limits; `§2 Language.x`; `§3 Format`; `§4 Paragraph.x`,
`§4 ParagraphChoice`; `§5 Change.x`, `§5 DoubtfulLine.x`, `§5 RepairResult.x`; `§6 Break.x`; `§7
CheckRequest.x`, `Finding.x`, `Summary.x`, `MainMessage.x`; `§8` = errors. `M1`, `R1`–`R10` are
sections of research.md.

**Research material**: the prototype and the downloaded articles are in the session scratchpad and may
be gone. No task depends on them: rules are in research.md, and test texts are made in the repository.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: can run in parallel (different files, no dependency on incomplete tasks)
- **[Story]**: US1–US4 map to the user stories in spec.md

---

## Phase 1: Setup

- [X] T001 Create the module `crates/core/src/structure/` with empty `mod.rs`, `format.rs`, `sentences.rs`, `paragraphs.rs`, `repair.rs`, `breaks.rs`, `lang/mod.rs`, `lang/en.rs`, `lang/ru.rs`, `lang/zh.rs`, declared in `crates/core/src/lib.rs`; no new dependency in any `Cargo.toml` (plan.md Project Structure)
- [X] T002 Before any rule is moved, record what today's code finds: a test in `crates/core/tests/structure_english.rs` with a snapshot in `crates/core/tests/snapshots/` of all blocks, sentences and rule findings for every text of `crates/core/src/write/eval_write_v1.json`, each one also as an email and wrapped at 72 characters. It must pass on the unchanged code and stay unchanged through Phase 2 (plan.md Risks, first row)

---

## Phase 2: Foundational (blocking)

### Tests (write first)

- [X] T003 [P] Recognition tests in `crates/core/tests/structure_lang.rs`: made paragraphs in English, Spanish, French, German, Russian, Ukrainian and Chinese; fewer than 5 words; a list of names takes the language of the whole text; at least 95 % right for the four Latin languages (FR-023, SC-012; R7; data-model.md §1 KNOWN_SHARE, §2 Language.common_share, §2 Language.other_letters)
- [X] T004 [P] Made-up language in `crates/core/tests/structure_made_up.rs`: a `Language` value with its own end mark, common words and hyphen rule is registered in the test only; it is recognised and divided. Repair and breaks are added in T036 and T045. A second one that supports only `sentences` names what is missing (FR-024, SC-011; data-model.md §2 Language.supports)
- [X] T005 [P] Format tests in `crates/core/tests/structure_format.rs`: each role of data-model.md §3 Format in Markdown and Org; `*` and `#` in both; TODO words and tags left out of Org headings; unclosed blocks end with the text; the format from file names; the same text in both formats has the same roles (FR-025, SC-013; data-model.md §3 Format)
- [X] T006 [P] Sentence tests in `crates/core/tests/structure_sentences.rs`: the 18 cases of R9 with direct speech and initials; "т. е.", "Рис. 22.", "Dr. Smith", "1 : 10"; Chinese 。！？ without spaces; mixed languages by paragraph (R9; data-model.md §2 Language.end_marks, §2 Language.abbreviations, §2 Language.abbreviations_mid)
- [X] T007 [P] Paragraph tests in `crates/core/tests/structure_paragraphs.rs`: numbers count paragraphs, lists and quotations but not headings, fixed blocks or email parts; places, sizes and first words; the nearest heading; choice `7` and `3-5`, unknown number, empty range (data-model.md §4 Paragraph.number, §4 Paragraph.kind, §4 Paragraph.first_words, §4 Paragraph.heading, §4 ParagraphChoice, §8)
- [X] T008 [P] Dependency test in `crates/core/tests/structure_alone.rs`: no file under `crates/core/src/structure/` names `write` or `llm`, and no file there except `lang/{en,ru,zh}.rs` names one language (FR-022, FR-024; plan.md Structure Decision)

### Implementation

- [X] T009 `Language`, `Languages::builtin()` and recognition of a paragraph's language in `crates/core/src/structure/lang/mod.rs` (R7; data-model.md §1 KNOWN_SHARE, §2 Language.code, §2 Language.name, §2 Language.script, §2 Language.other_letters, §2 Language.common_words, §2 Language.common_share, §2 Language.supports)
- [X] T010 [P] English in `crates/core/src/structure/lang/en.rs` with `en.json`; today's abbreviations move here from `crates/core/src/write/en/` and are used from here, not copied (data-model.md §2 Language.abbreviations, §2 Language.abbreviations_mid, §2 Language.keeps_hyphen, §2 Language.caption_words, §2 Language.topic_unit)
- [X] T011 [P] Russian in `crates/core/src/structure/lang/ru.rs` with `ru.json` (R3, R7, R9; data-model.md §2 Language.other_letters, §2 Language.abbreviations, §2 Language.keeps_hyphen, §2 Language.caption_words, §2 Language.topic_unit)
- [X] T012 [P] Chinese in `crates/core/src/structure/lang/zh.rs` with `zh.json` (R9; data-model.md §2 Language.end_marks, §2 Language.space_between_sentences, §2 Language.space_between_lines, §2 Language.caption_words, §2 Language.topic_unit)
- [X] T013 `Format` and one role per line in `crates/core/src/structure/format.rs` (R10; data-model.md §3 Format)
- [X] T014 Sentences in `crates/core/src/structure/sentences.rs`, moved from `crates/core/src/write/text.rs` and made to follow a `Language`; T002 stays unchanged (R9)
- [X] T015 `Structure`, `Paragraph` and `ParagraphChoice` in `crates/core/src/structure/mod.rs` and `crates/core/src/structure/paragraphs.rs`; `assumed` stays false until T048 (FR-001, FR-013; data-model.md §1 MAX_CHARS, §4 Paragraph.number, §4 Paragraph.kind, §4 Paragraph.start, §4 Paragraph.end, §4 Paragraph.chars, §4 Paragraph.sentences, §4 Paragraph.first_words, §4 Paragraph.heading, §4 Paragraph.lang, §4 Paragraph.assumed, §4 ParagraphChoice)
- [X] T016 Build `Document` in `crates/core/src/write/text.rs` on `structure`; email parts, words, figures and `CharMap` stay there; the public functions keep their names (plan.md Phases 1)

**Checkpoint**: full CI green; T002 and every test of 008 and 010 pass unchanged; nothing visible to
the user has changed.

---

## Phase 3: User Story 1 — Check a long text without headings (Priority: P1) 🎯 MVP

**Goal**: every finding names its paragraph, repeats are found without headings, chosen paragraphs are
checked alone, and Org files are read as Org.

**Independent Test**: quickstart.md §2.

### Tests (write first)

- [X] T017 [P] [US1] CLI tests for `text structure` in `crates/cli/tests/text.rs`: the table with and without headings, `--json`, `--format`, standard input, `.org` by its name, an empty text, an unsupported language (FR-002; contracts/cli.md `text structure`; data-model.md §8)
- [X] T018 [P] [US1] Parts tests in `crates/core/src/write/parts.rs`: groups of whole neighbouring paragraphs up to 600 characters; tone parts up to 2,000; no part crosses a heading unless the sections are very short; pairs from groups with the limits of 010; texts with headings give the same parts as before (FR-005, FR-006; R8; data-model.md §1 GROUP_CHARS)
- [X] T019 [P] [US1] Analyze tests in `crates/core/tests/write_analyze.rs` with scripted answers: a 24,000-character report without headings has its paragraphs numbered in what the engine reads, and no such number in findings, quotes or places; both places of a repeat name their paragraph; goal, next steps and main message are asked once; the main message is uncertain; a report with headings sends exactly the requests of 010 (FR-003, FR-006, FR-007; R8; data-model.md §7 Finding.paragraph, §7 Finding.heading, §7 MainMessage.uncertain)
- [X] T020 [P] [US1] Choice tests in `crates/core/tests/write_analyze.rs` and `crates/core/tests/write_rules.rs`: with chosen paragraphs all findings lie in them with whole-text places; what needs the whole text goes to `not_run`; not together with sections (FR-004; data-model.md §4 ParagraphChoice, §7 CheckRequest.paragraphs, §8)
- [X] T021 [P] [US1] Org tests in `crates/core/tests/write_rules.rs`: one report as Markdown and as Org gives the same findings by quote and paragraph; tables, source blocks, properties, keywords and comments give none (FR-025, SC-013; data-model.md §7 CheckRequest.format)
- [X] T022 [P] [US1] CLI tests in `crates/cli/tests/write.rs` and `crates/cli/tests/write_review.rs`: findings name their paragraph; `--paragraph 3-5` twice; `--paragraph` with `--section` exits 2; `--format` in `check`, `review`, `sections` and `wordings`; the uncertain main message (contracts/cli.md `write check`, `write review`)

### Implementation

- [X] T023 [US1] `CheckRequest.format`, `CheckRequest.paragraphs`, `Finding.paragraph` and `Finding.heading` in `crates/core/src/write/mod.rs`, left out when empty; the rule part reads only chosen paragraphs (data-model.md §7 CheckRequest.format, §7 CheckRequest.paragraphs, §7 Finding.paragraph, §7 Finding.heading)
- [X] T024 [US1] Groups, tone parts and pairs from paragraphs where headings are missing or a section is too long, in `crates/core/src/write/parts.rs` (R8; data-model.md §1 GROUP_CHARS)
- [X] T025 [US1] Long path in `crates/core/src/write/long.rs`, `crates/core/src/write/analyze.rs` and `crates/core/src/write/plan.rs`: numbered paragraphs in what the model reads, their removal from answers, chosen paragraphs, `MainMessage.uncertain` (R8; data-model.md §7 MainMessage.uncertain, §4 ParagraphChoice)
- [X] T026 [US1] `format` for sections and wordings in `crates/core/src/write/parts.rs` and `crates/core/src/write/wording.rs`
- [X] T027 [US1] `text structure` with the shared options in `crates/cli/src/cmd/text.rs`, declared in `crates/cli/src/cmd/mod.rs` and `crates/cli/src/main.rs` (contracts/cli.md Shared options, `text structure`)
- [X] T028 [US1] `--paragraph`, `--format`, the place of each finding and the uncertain main message in `crates/cli/src/cmd/write/mod.rs`, `crates/cli/src/cmd/write/review.rs` and `crates/cli/src/output/findings.rs` (contracts/cli.md `write check`, `write review`)
- [X] T029 [US1] The long evaluation texts also without headings, scored apart, with the late main message as its own figure, in `crates/core/src/write/eval.rs`; the headings are taken out by the program, not stored twice (SC-001, SC-002)
- [X] T030 [US1] Run `offlinegloss eval --only write` with `gemma-4-e2b-q4km` on the reference laptop, with and without headings; SC-001 and SC-002 into `specs/011-text-structure/research.md` as section E1 (quickstart.md §2)

**Checkpoint**: a long report without headings is checked as well as with them. Stop for the user to
try it.

---

## Phase 4: User Story 2 — Turn raw OCR text into readable text (Priority: P1)

**Goal**: `text repair` gives whole sentences in paragraphs and lists every change with its reason.

**Independent Test**: quickstart.md §3.

### Tests (write first)

- [X] T031 [US2] Damage generator with fixed seeds in `crates/core/tests/common/damage.rs`: wrapping at different widths, split words, page numbers, scraps, captions, blank lines kept or lost, indents; undamaged source texts written for this project in English, Russian and Chinese in `crates/core/tests/fixtures/structure/` (M1; no text of the maintainer's book)
- [X] T032 [P] [US2] Measured repair tests in `crates/core/tests/structure_repair.rs`, separately by language: SC-003, SC-004, and SC-005 with blank lines or indents left; the share of starts found without them is printed, with no limit (R1, R2)
- [X] T033 [P] [US2] Rule tests in `crates/core/tests/structure_repair.rs`: hyphens by the order of R3 with and without a dictionary function; dialogue, verses, lists, tables and capitals stay; a paragraph joined over a page number; noise in doubt stays and is listed; a caption in a sentence is moved and always doubtful; Chinese without spaces; Org and Markdown marks stay (US2; R2, R3, R4; data-model.md §1 SHORT_LINE, §5 Change.kind, §5 Change.certain, §5 DoubtfulLine.text)
- [X] T034 [P] [US2] Safety tests in `crates/core/tests/structure_repair.rs` for every made text: the letters, figures and marks of the result are those of the original besides FR-010, and in the same order besides moved captions; repairing twice changes nothing; refusing one change, one kind and all of them; ids stay the same for the same text; an unknown id or kind is refused (FR-010, FR-011; data-model.md §5 Change.id, §5 RepairResult.text)
- [X] T035 [P] [US2] "Looks raw" tests in `crates/core/tests/structure_repair.rs`: damaged texts are named; the evaluation texts of 008 and 010, `README.md` and `docs/*.md` are not (FR-014; R4)
- [X] T036 [P] [US2] Repair of the made-up language in `crates/core/tests/structure_made_up.rs` (SC-011)
- [X] T037 [P] [US2] CLI tests in `crates/cli/tests/text.rs`: text on standard output and summary on standard error; `--list`, `--refuse`, `--review`; `--out` refuses an existing file; `--replace` asks, and needs `--yes` without a terminal; the original is unchanged in every other case; nothing to repair; only noise (FR-012; contracts/cli.md `text repair`)

### Implementation

- [X] T038 [US2] The list of changes in `crates/core/src/structure/repair.rs`: lines, hyphens, page numbers, noise, captions, doubtful lines (R2, R3, R4; data-model.md §1 SHORT_LINE, §2 Language.keeps_hyphen, §2 Language.caption_words, §5 Change.id, §5 Change.kind, §5 Change.certain, §5 Change.line, §5 Change.before, §5 Change.after, §5 Change.reason, §5 DoubtfulLine.line, §5 DoubtfulLine.text)
- [X] T039 [US2] The text from the changes that are not refused, `RepairResult` and `looks_raw` in `crates/core/src/structure/repair.rs` (FR-010, FR-011, FR-014; data-model.md §5 RepairResult.text, §5 RepairResult.lang, §5 RepairResult.counts, §5 RepairResult.changes, §5 RepairResult.doubtful_lines, §5 RepairResult.nothing_to_do)
- [X] T040 [US2] The function "is this a known word" from the installed dictionaries in `crates/core/src/backend/local.rs`; without dictionaries the repair works (FR-009; R3)
- [X] T041 [US2] `text repair` with all options in `crates/cli/src/cmd/text.rs`, saving through `Source` of `crates/core/src/write/review.rs` (contracts/cli.md `text repair`)
- [X] T042 [US2] `Summary.looks_raw` in `crates/core/src/write/mod.rs` and its line in `crates/cli/src/output/findings.rs`; tests in `crates/core/tests/write_rules.rs` and `crates/cli/tests/write.rs` (FR-014; data-model.md §7 Summary.looks_raw)
- [X] T043 [US2] Measure the maintainer's OCR book on this computer only: SC-007 and the counts per kind into `specs/011-text-structure/research.md` E2, with no text of the book. If more than 5 % start wrong, improve the rules first, without adding a rule for this book alone (R4)

**Checkpoint**: the OCR book is readable. Stop for the user to try it.

---

## Phase 5: User Story 3 — Split one solid block (Priority: P2)

**Goal**: places for new paragraphs with reasons, accepted or skipped one by one.

**Independent Test**: quickstart.md §4.

### Tests (write first)

- [X] T044 [P] [US3] Measured break tests in `crates/core/tests/structure_breaks.rs`: paragraphs of the source texts of T031 are joined; SC-006 against the same number of evenly spaced breaks, separately by language, with enough blocks for a steady figure (R5)
- [X] T045 [P] [US3] Rule tests in `crates/core/tests/structure_breaks.rs` and `crates/core/tests/structure_made_up.rs`: always at a sentence start; number and distance of the breaks; the reason names words that are frequent only on one side; no proposal for a short block, a list or a quotation; accepting puts one blank line and changes nothing else, also in a wrapped paragraph; the made-up language (FR-015, SC-011; data-model.md §1 SPLIT_SENTENCES, §1 BREAK_WINDOW, §1 MIN_SIDE, §6 Break.at, §6 Break.before, §6 Break.after, §6 Break.reason)
- [X] T046 [P] [US3] Solid block tests in `crates/core/tests/structure_paragraphs.rs` and `crates/core/tests/write_analyze.rs`: a block over the limit gets assumed paragraphs, one of 12 short sentences does not, the text is unchanged, the result says how many; after saving the breaks the same paragraphs are real ones (FR-001, FR-008; US3.4; data-model.md §1 SOLID_SENTENCES, §4 Paragraph.assumed, §7 Summary.assumed_paragraphs)
- [X] T047 [P] [US3] CLI tests in `crates/cli/tests/text.rs`: the list, `--review` with accept, skip, all and stop, `--accept` with numbers and `all`, `--out` and `--replace`, no proposals; `~` in `text structure` (FR-017; contracts/cli.md `text breaks`)

### Implementation

- [X] T048 [US3] Break proposals, reasons and accepting in `crates/core/src/structure/breaks.rs`, without a model; assumed paragraphs from them in `crates/core/src/structure/paragraphs.rs` (FR-016; R5; data-model.md §1 SPLIT_SENTENCES, §1 BREAK_WINDOW, §1 MIN_SIDE, §1 SOLID_SENTENCES, §2 Language.topic_unit, §4 Paragraph.assumed, §6 Break.id, §6 Break.paragraph, §6 Break.at, §6 Break.quote, §6 Break.before, §6 Break.after, §6 Break.reason)
- [X] T049 [US3] `text breaks` and the `~` mark in `crates/cli/src/cmd/text.rs` (contracts/cli.md `text breaks`, `text structure`)
- [X] T050 [US3] `Summary.assumed_paragraphs` in `crates/core/src/write/mod.rs` and `crates/core/src/write/long.rs`, and its line in `crates/cli/src/output/findings.rs` (FR-008; data-model.md §7 Summary.assumed_paragraphs)

**Checkpoint**: a solid block becomes paragraphs that the user has agreed to.

---

## Phase 6: User Story 4 — Be told that a paragraph is too long (Priority: P2)

**Goal**: the existing finding `long_paragraph` says where to break, in English, Russian and Chinese.

**Independent Test**: quickstart.md §5.

### Tests (write first)

- [X] T051 [P] [US4] Rule tests in `crates/core/tests/write_rules.rs`: a planted overlong paragraph with two topics in each language gives one finding with at least one break; in an email 6 sentences are reported and 5 are not; in a document 201 words (351 Chinese characters) are and 200 (350) are not, and 8 short sentences are not; passing both limits gives one finding; fewer than four sentences give a finding without a break; lists, tables, quotations and code give none; each setting changes its limit in every language and 0 switches it off; `--only long_paragraph` and `write.off`; email findings in English keep category, rule, place and reason (US4; FR-018; R6; data-model.md §1 PARAGRAPH_SENTENCES, §1 PARAGRAPH_WORDS, §1 CHARS_PER_WORD, §7 Finding.breaks)
- [X] T052 [P] [US4] Language tests in `crates/core/tests/write_rules.rs`: Russian and Chinese texts always give `lang` and a `not_run` list with the reason `language`, also without findings; the AI check of them is declined with the message; Spanish names the three supported languages (FR-020, FR-023; data-model.md §7 Summary.lang, §8)
- [X] T053 [P] [US4] Review tests in `crates/core/tests/write_review.rs`, `crates/core/tests/write_marks.rs` and `crates/cli/tests/write_review.rs`: accepting break 1–3 changes only the white space; skip; dismiss; a `long_paragraph` dismissed by the version before this feature stays hidden (US4.2; FR-018)
- [X] T054 [P] [US4] Work texts for SC-009: at least 20 complete, well-divided emails, reports and notes in Russian and 20 in Chinese in `crates/core/tests/fixtures/structure/`, beside the English texts of 008 and 010; the test in `crates/core/tests/structure_long.rs` allows a finding in at most 1 of 10, separately by language (SC-009; R6)

### Implementation

- [X] T055 [US4] The setting `paragraph_words` and 0 for `paragraph_sentences` in `crates/core/src/write/profile.rs`, `crates/core/src/settings.rs` and `crates/cli/src/cmd/config.rs`, where a limit the user has set stays in force; both limits, `Finding.breaks` and the breaks of `long_paragraph` in `crates/core/src/write/mod.rs` and `crates/core/src/write/rules/sentences.rs`; the name `long_paragraph` for `only` and `off` in `crates/core/src/write/mod.rs` and `crates/core/src/settings.rs`; the reason for words in `crates/core/src/write/en/reasons.json`; update the T002 snapshot and the test `long_paragraphs` only for documents (FR-018; data-model.md §1 PARAGRAPH_SENTENCES, §1 PARAGRAPH_WORDS, §1 CHARS_PER_WORD, §7 Finding.breaks)
- [X] T056 [US4] Russian and Chinese in the check without a model: `validate_text`, `Summary.lang`, `not_run` with `language` and the messages in `crates/core/src/write/mod.rs` and `crates/core/src/write/analyze.rs` (FR-020; data-model.md §7 Summary.lang, §8)
- [X] T057 [US4] Accepting a break in `crates/core/src/write/review.rs` and `crates/cli/src/cmd/write/review.rs` (contracts/cli.md `write review`)
- [X] T058 [US4] The best break, the language line and `--only long_paragraph` in `crates/cli/src/output/findings.rs` and `crates/cli/src/cmd/write/mod.rs`; no grade for Russian and Chinese; tests in `crates/cli/tests/write.rs` (contracts/cli.md `write check`)

**Checkpoint**: all four stories work in the command line.

---

## Phase 7: API and MCP

### Tests (write first)

- [X] T059 [P] Route tests in `crates/server/tests/routes.rs`: the three paths, instant while a model job runs; `refuse` with ids and kinds; `format`; `paragraphs` as numbers and ranges and not with `sections`; Russian with `rules` gives a result and with `model` is `invalid_input`; `info` names the new operations and features (contracts/http-api.md)
- [X] T060 [P] MCP tests in `crates/server/tests/mcp_http.rs`: the three tools with their hints; the new fields of `check_text`, `list_sections` and `suggest_wordings` (contracts/mcp-tools.md)
- [X] T061 [P] Client tests in `crates/remote/tests/contract.rs`: new requests and answers; an older server without the features gives the "server is older" message and keeps what it can do (plan.md Design notes, last point)
- [X] T062 [P] Privacy test in `crates/server/tests/privacy.rs`: texts, first words, headings, repairs and reasons of the new paths are in no file or log (FR-021)

### Implementation

- [X] T063 Request and answer types, operations and `FEATURES` in `crates/core/src/api.rs`; the functions in `crates/core/src/backend.rs`, `crates/core/src/backend/local.rs` and `crates/server/src/ollama.rs` (contracts/http-api.md)
- [X] T064 Paths in `crates/server/src/routes.rs` and `crates/server/src/ops.rs`, never waiting for the model (contracts/http-api.md)
- [X] T065 Tools in `crates/server/src/mcp.rs` (contracts/mcp-tools.md)
- [X] T066 The remote client in `crates/remote/src/backend.rs`, so that `--paragraph` and Org files work with a server; `text …` stays on this machine, so T063 needs no functions in the backends (contracts/http-api.md, Older servers and clients)
- [X] T067 New paths, fields and tools in `docs/api.md` with examples that `crates/server/tests/api_doc.rs` runs
- [X] T068 Compatibility: the recorded clients in `crates/server/tests/compat.rs` pass unchanged (SC-010)

**Checkpoint**: everything is available in the command line, the API and MCP (FR-019).

---

## Phase 8: Polish & Cross-Cutting

- [X] T069 [P] Speed test marked `#[ignore]` in `crates/core/tests/structure_speed.rs`, release mode: structure, repair and breaks of 100,000 characters under 2 s, in each language (SC-008; data-model.md §1 MAX_CHARS)
- [X] T070 [P] `docs/cli.md`, `README.md`, `docs/architecture.md` and `docs/writing-assistant-inputs.md`: the `text` commands, the two paragraph limits and their settings, kinds of files, the limits found in R1, R7 and R8, and how to add a language (FR-024)
- [X] T071 Final measurements into `specs/011-text-structure/research.md` E6: SC-003 to SC-006, SC-009 and SC-012 from the tests; the evaluation with the model again if anything after T030 changed what the model reads
- [X] T072 Run all of `specs/011-text-structure/quickstart.md`, including fmt, clippy, tests and the build without `local`, and record the results there; row 011 in `docs/roadmap.md`

---

## Dependencies & Execution Order

- **Setup → Foundational**: block everything. T002 is finished before T010 and T014 move any rule.
- **US1 (Phase 3)**: needs Phase 2.
- **US2 (Phase 4)**: needs Phase 2; T042 needs T023. Independent of the rest of US1.
- **US3 (Phase 5)**: needs Phase 2, the source texts of T031, and T025 for T050.
- **US4 (Phase 6)**: needs US3 (T048) and T023.
- **API and MCP (Phase 7)**: after the stories. **Polish (Phase 8)**: last.

### Within each story

Tests first (they must fail), then core, then the command line, then the measurement. Tasks that change
the same file are done one after the other, also when marked [P] against other files:
`structure_repair.rs` (T032–T035), `write_analyze.rs` (T019, T020, T046), `write_rules.rs` (T020, T021,
T042, T051, T052), `cli/tests/text.rs` (T017, T037, T047).

## Parallel Examples

```text
# Phase 2 tests:           T003 lang   T004 made-up   T005 format   T006 sentences   T007 paragraphs   T008 alone
# Phase 2 implementation:  T009 → T010 en, T011 ru, T012 zh;  T013 format beside them
# US1 tests:               T017 cli text.rs   T018 parts.rs   T019 write_analyze.rs   T021 write_rules.rs   T022 cli write.rs
# US2 tests:               T031 → T032 to T035 (one file);  T036 made-up and T037 cli beside them
# US3 tests:               T044 → T045 (one file);  T046 and T047 beside them
# US4 tests:               T051 → T052 (one file);  T053 and T054 beside them
# Phase 7 tests:           T059 routes   T060 mcp   T061 contract   T062 privacy
```

## Implementation Strategy

1. **MVP**: Phases 1–3. Long texts without headings are checked; stop for the user to try it.
2. **US2**: repair of raw text; stop for the user to try it on their own OCR text.
3. **US3, US4**: breaks, then the finding that uses them.
4. API and MCP, polish, then the pull request when the user asks for it.
