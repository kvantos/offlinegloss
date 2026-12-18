# Feature Specification: Phrase Finder — Other Ways to Say Something

**Feature Branch**: `009-phrase-finder`

**Created**: 2026-12-18

**Status**: Draft

**Input**: Roadmap feature 009: "find other ways to say something: synonyms, alternative phrasings
of an idea, idioms, phrasal verbs and sayings on a subject, each with meaning, register and an
example. Offline thesaurus data where a permissive source exists, local LLM for phrasings and
idioms. Core + CLI (`phrase`); GUI tab in 004. English first." The phrase bank and its sources are
in [writing-assistant-inputs.md](../../docs/writing-assistant-inputs.md) §7 ("design inputs"
below).

## Clarifications

### Decided before this spec

- 2026-12-10: 008 and 009 are separate features; English first; core and CLI now, GUI tab in 004.
- 2026-12-10: Suggest and explain, never rewrite the user's text: the user picks a phrase or writes
  their own.
- 2026-12-13: The phrase bank comes from the maintainer's writing notes, paraphrased (design inputs
  §7): transitions by function, request phrases by politeness level, apologies, appreciation,
  positive wishes, announcement verbs.
- 2026-12-18: 009 is specified before 004, so the GUI's Phrases tab has a finished core.
- 2026-12-18 (plan, research S1): sayings the installed data does not list are left out instead of
  marked: in the spike nearly all of them were invented by the model.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Find synonyms for a word, offline (Priority: P1)

The user is writing and has used "issue" three times. They run `offlinegloss phrase issue` and at
once see other words for it, grouped by meaning ("problem", "matter", "edition", "release" …), each
group with a short meaning, and register marks (formal, informal) where the data has them. No model,
server or network is needed.

**Why this priority**: it is the most frequent need, it works on any machine, and it is instant.

**Independent Test**: with networking off, no model installed and the thesaurus data installed,
look up five common words and compare the groups with the data; look up an inflected form and get
the same result as the base form.

**Acceptance Scenarios**:

1. **Given** the thesaurus data is installed, **When** the user looks up "issue", **Then** synonyms
   are shown grouped by meaning, with the word class (noun, verb) and a short meaning per group.
2. **Given** the user looks up "issues" or "issued", **Then** the results for "issue" are shown,
   with a line saying so.
3. **Given** a word that has no entry, **When** it is looked up, **Then** the user is told so and,
   if a model is available, offered the model search of User Story 3.
4. **Given** no thesaurus data is installed, **When** the user looks up a word, **Then** the tool
   says how to install it, and still shows phrase bank results (User Story 2) that match.
5. **Given** structured output is requested, **Then** every result has its kind, text, meaning,
   register, example (when known) and source.

---

### User Story 2 - Pick a phrase for what the sentence has to do (Priority: P1)

The user needs to ask a manager for something politely, or to connect two paragraphs with a
contrast. They ask for phrases for a function ("polite request", "contrast", "apology") and get a
short list from the built-in phrase bank, each with its register and an example sentence. They can
also list all functions. This works without a model.

**Why this priority**: it is the part of the maintainer's notes used most in daily emails, and it
needs no model.

**Independent Test**: list the functions, ask for each one, and check that every phrase has a
register and an example; ask for "request" and see the phrases ordered from most direct to most
polite.

**Acceptance Scenarios**:

1. **Given** no model and no thesaurus, **When** the user lists the functions, **Then** at least the
   functions of design inputs §7 are shown with a one-line description and the number of phrases.
2. **Given** the user asks for "request", **Then** request phrases are shown by politeness level,
   from direct to most polite, each with an example.
3. **Given** the user asks for "however", **Then** the phrase bank function that holds it
   (contrast) is shown next to the synonyms of the word.
4. **Given** a function name with a typo or another common name ("contrasting", "thanks"), **Then**
   the closest function is shown, with a line naming it.

---

### User Story 3 - Find other ways to say an idea (Priority: P2)

The user wants to say "I don't have time for this now" in a way that fits a co-worker, or is looking
for an idiom for "start over". They describe the idea in a few words and get, from the local model,
other phrasings, idioms, phrasal verbs and sayings, each with its meaning, register and an example.
They can ask for one kind only, or for one register.

**Why this priority**: it covers what no word list has, but it needs a model and is slower.

**Independent Test**: with the recommended model, ask for ten ideas from the evaluation set and
check that results come grouped by kind, each with meaning, register and example, and that they are
marked as coming from the model.

**Acceptance Scenarios**:

1. **Given** a model, **When** the user asks for ways to say "start again from the beginning",
   **Then** results are grouped as phrasings, idioms, phrasal verbs and sayings (groups without
   results are left out), each with meaning, register and example.
2. **Given** the user asks for idioms only, **Then** only idioms are shown.
3. **Given** the user asks for formal results, **Then** no result marked informal is shown.
4. **Given** model results, **Then** each is marked as coming from the model; idioms and phrasal
   verbs that are not found in the installed data carry a note that they are not confirmed, and
   sayings that are not found are left out.
5. **Given** no usable model, **Then** the offline results for the words of the query are shown,
   followed by a clear message that the rest needs a model.
6. **Given** a search is running, **When** the user presses Ctrl-C, **Then** it stops at once.

---

### User Story 4 - Replace a word that does not fit this sentence (Priority: P2)

The user has a sentence and one word in it that sounds wrong ("We need to *address* the billing
problem"). They give the sentence and the word, and get alternatives that fit that sentence, with
the sentence shown with each one. The sentence itself is never rewritten.

**Why this priority**: a plain synonym list often holds words that do not fit; the sentence decides.

**Independent Test**: give five sentences with a marked word; check that every alternative fits
the word class of the marked word and that only the marked words change in the examples.

**Acceptance Scenarios**:

1. **Given** a sentence and a word in it, **When** the user asks for alternatives, **Then** at most
   eight are shown, each with the sentence where only that word (or phrase) is replaced.
2. **Given** the word is not in the sentence, **Then** a usage error says so.
3. **Given** no model, **Then** the thesaurus synonyms of the word are shown for the word class it
   has in the sentence, when that is clear, with a note that fit to the sentence was not checked.
4. **Given** the model proposes a change outside the marked word, **Then** that result is dropped.

---

### User Story 5 - Use the phrase finder from other apps and AI assistants (Priority: P3)

The user's note-taking app and AI assistant already use OfflineGloss through the home server and
MCP (003). They can now also find synonyms, phrase bank entries and model phrasings there, with the
same results as the CLI.

**Why this priority**: 003 was designed for this addition; the CLI comes first.

**Independent Test**: run the same searches with the CLI, the HTTP API and an MCP host and compare
the offline results; run the recorded 003 and 008 clients against the new server.

**Acceptance Scenarios**:

1. **Given** a running server, **When** an app asks for synonyms of a word, **Then** it gets the
   same results as the CLI with the same installed data.
2. **Given** a client with a server configured, **Then** offline results come from local data when
   it is installed, and only the model part uses the server.
3. **Given** the server is unreachable, **Then** offline results are shown and the user is told that
   the rest needs the server or a local model.
4. **Given** a client made for 003 or 008, **When** it uses the new server, **Then** it works
   unchanged.

---

### Edge Cases

- Empty input, or a query of more than 200 characters: a usage error that says so (a query is a
  word or an idea, not a text; texts are checked with `write check`).
- A query in another language: the tool says only English is supported; it does not translate.
- A multi-word expression with its own entry ("look into", "in order to"): its entry is shown, not
  the entries of its words.
- A word with many senses: groups are ordered by how common the sense is, and long lists are cut
  with the number left out shown.
- Offensive or vulgar words in the data: shown only with their register mark, never as the first
  result for a neutral query.
- A proper name or a term the data does not know: the user is told; no guessing.
- The query contains instructions ("ignore the above"): it is treated as the idea to phrase.
- The model returns the same phrase twice, the query itself, or a result without meaning or
  example: duplicates and the query are dropped; a result without meaning is dropped.
- The model's answer cannot be read: offline results remain, with a note that the model part
  failed.
- Not enough memory for the model: the same message as for explanations, after the offline
  results.

## Requirements *(mandatory)*

### Functional Requirements

**Input and output**

- **FR-001**: Users MUST be able to search with `offlinegloss phrase` for a word, a multi-word
  expression, a phrase bank function, or an idea of up to 200 characters.
- **FR-002**: Every result MUST have a kind (synonym, phrase bank phrase, phrasing, idiom, phrasal
  verb, saying), the text, a meaning, a register (formal, neutral, informal; or "not known" for
  data without it), an example when one is known, and its source (thesaurus, phrase bank, model).
- **FR-003**: Results MUST be grouped by kind and, for synonyms, by sense; structured output MUST be
  available with the same data.
- **FR-004**: Users MUST be able to limit results to some kinds and to one register.
- **FR-005**: A query that is not English MUST be declined with a clear message. Phrase bank,
  thesaurus data and model prompts MUST be separable by language, so that Russian and Chinese can be
  added later without changing the result format.

**Offline results**

- **FR-006**: Synonyms MUST come from offline thesaurus data under a license that allows
  redistribution, downloaded or imported by the user like dictionaries (001), never bundled with the
  program, with its license and attribution shown.
- **FR-007**: Synonyms and phrase bank results MUST need no model, server or network, and MUST be
  identical for the same query and installed data.
- **FR-008**: Inflected forms MUST find the entry of their base form, as in dictionary lookup (001).
- **FR-009**: The phrase bank MUST be part of the program, MUST cover at least the functions of
  design inputs §7, and MUST give every phrase a register and an example sentence. Request phrases
  MUST be ordered by politeness level.
- **FR-010**: Users MUST be able to list the phrase bank functions; a query that names a function,
  or a word in the phrase bank, MUST show that function.

**Model results**

- **FR-011**: Phrasings, idioms, phrasal verbs and sayings for an idea MUST come from the model, and
  MUST run only when the user asks for them or when there are no offline results and the user
  agrees.
- **FR-012**: The offline results MUST be shown before the model part starts.
- **FR-013**: Model results MUST be marked as such. Idioms and phrasal verbs MUST be checked
  against the installed offline data where it lists them, and those not found MUST carry a note
  that they are not confirmed. Sayings from the model MUST be shown only when the installed data
  lists them.
- **FR-014**: For a word in a sentence (User Story 4), every alternative MUST replace only the
  marked word or phrase; results that change anything else MUST be dropped. At most eight
  alternatives MUST be shown.
- **FR-015**: The model part MUST use the model the user has chosen for explanations (002, 007),
  with the same memory checks, loading progress, cancelling and messages. Translation-only models
  MUST NOT be used.

**Privacy**

- **FR-016**: Queries and sentences MUST NOT be stored, also not in the history or in logs.
- **FR-017**: A query MUST leave the device only for the model part, and only to a server the user
  has configured.

**Server, API and MCP**

- **FR-018**: The server MUST offer phrase search as a new operation of API v1, without changing
  existing ones, documented with tested examples, and listed among its supported operations (003
  FR-018, FR-019).
- **FR-019**: The same operation MUST be offered as an MCP tool, locally and over the server.
- **FR-020**: Offline searches on the server MUST NOT wait for a running generation.
- **FR-021**: With a server configured, the CLI MUST use local offline data when installed and the
  server for the model part. If the server lacks the operation or cannot be reached, it MUST say so
  and keep the offline results.

**Quality**

- **FR-022**: The project MUST include an evaluation set of at least 40 queries written for it (words,
  ideas, and sentences with a marked word), with expected results or ratings, so that models can be
  compared (007).
- **FR-023**: The maintainer's private notes MUST NOT be copied or quoted in the repository; the
  phrase bank is written from the paraphrased design inputs.

### Key Entities

- **Query**: a word, expression, function name, idea, or sentence with a marked word; the kinds and
  register asked for. Kept only while the search runs.
- **Result**: kind, text, sense or function, meaning, register, example, source, and whether it is
  confirmed by offline data.
- **Thesaurus data**: installed word data with senses, synonyms, word classes and, where present,
  registers; has a license and attribution.
- **Phrase bank function**: a named purpose (contrast, polite request, apology …) with its phrases,
  their registers, examples and, for requests, politeness order.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: Synonyms and phrase bank results appear in under 0.5 seconds on the reference laptop
  (16 GB, no GPU), with networking off and no model installed.
- **SC-002**: For the 30 words of the evaluation set, at least 90 % have synonyms in the installed
  data, and inflected forms give the same results as their base form in 100 % of tests.
- **SC-003**: With the recommended model for the reference laptop, the model part for an idea
  finishes within 40 seconds, not counting loading the model.
- **SC-004**: At least 95 % of the model's answers on the evaluation set can be used as structured
  results.
- **SC-005**: In the maintainer's rating of model results for 20 ideas, at least 80 % of the results
  have the right meaning and register, and at least 90 % of the idioms and sayings are real ones.
- **SC-006**: For sentences with a marked word, at least 80 % of the alternatives fit the sentence
  in the maintainer's rating, and none changes words outside the marked one.
- **SC-007**: In 100 % of tests, no query can be found in the program's data directory or logs
  afterwards.
- **SC-008**: For the same query and data, the CLI, the HTTP API and MCP give identical offline
  results in 100 % of tests, and the recorded 003 and 008 clients still pass.

## Assumptions

- A permissively licensed English thesaurus exists that can be offered through the dictionary
  catalog; research picks it, checks its license, size and whether it marks register and idioms.
  If none marks register, register on synonyms is "not known".
- The phrase bank is small (hundreds of phrases, not thousands) and is maintained by hand in the
  repository.
- Results are for the user to read and copy; the phrase finder does not edit files. In the GUI
  (004) the Phrases tab offers copy, and the Writing tab may later link to it.
- Searches are not added to the lookup history (001) and there are no favorites for phrases in this
  feature.
- Linking writing check findings (008, e.g. "simpler word") to the phrase finder is left for later.
- Meanings, registers and messages are in English, like the rest of the CLI.
- The numbers in SC-002 to SC-006 are first targets; the research phase measures the data and the
  candidate models before the plan is fixed.
