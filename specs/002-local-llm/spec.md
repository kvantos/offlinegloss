# Feature Specification: Local AI Translation and Word Explanation

**Feature Branch**: `002-local-llm`

**Created**: 2026-12-07

**Status**: Draft

**Input**: User description: "002-local-llm: Local AI translation and word explanation, fully
offline, on top of feature 001 (dictionary lookup). Users download a language model from a curated
model catalog (name, size, minimum RAM, recommended per platform, sha256; resumable download with
verification, like dictionaries) or import their own GGUF file on desktop. They can then translate
text between Chinese, English and Russian (auto-detect source language, output streams as it is
generated, Ctrl-C/cancel stops it immediately) and ask for an explanation of a word, optionally
with a context sentence: the explanation is grounded on the installed dictionary entries for that
word and returns a structured result (lemma, part of speech, pronunciation, meaning in context,
senses, examples with translations, grammar and usage notes), with a fallback to unstructured text
if the model output cannot be parsed. Before loading a model the app checks available memory and
warns or refuses if the model will not fit. The model is loaded lazily on first use and can be
unloaded. Dictionary-only mode never translates sentences: with no model installed, translate
reports that a model is needed and lookup keeps working. An eval command runs a fixed set of
zh/en/ru sentences and words through the current model and writes a report for comparing models
and prompts. Primary interface for this feature is the CLI (translate, explain, model
subcommands); GUI comes in a later feature. Privacy: nothing leaves the device except the model
downloads the user starts. Target hardware: desktop Linux/macOS, and the design must stay workable
for Android phones with 6–8 GB RAM (1.5–4B parameter models, 4-bit quantized). The research phase
includes the llama.cpp spike (desktop and Android) and the choice of default models."

## Clarifications

### Session 2026-12-07

- Q: Should AI translations and word explanations be saved in the local history (and be
  markable as favorites), like dictionary lookups? → A: Yes, both, under the existing history
  setting and "no history" option (FR-025).
- Q: Is an arm64 Android phone with 6–8 GB of memory available for the research measurements? →
  A: No real phone; use an arm64 Android emulator. Real-phone speed moves to feature 005
  (FR-030, SC-008).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Translate text offline with a downloaded model (Priority: P1)

A reader has a paragraph in Chinese, Russian or English and wants it in one of the other two
languages. They install a recommended language model once from the model catalog, then translate
text from the command line. The source language is detected automatically, the translation
appears word by word as it is produced, and they can stop it at any moment. Nothing they type
leaves their computer.

**Why this priority**: Sentence translation is what the dictionary alone cannot do and the main
reason to add a model. Installing a model is part of this story because translation is useless
without one; with only this story the product already delivers private offline translation.

**Independent Test**: On a machine with dictionaries from feature 001, install the recommended
model from the catalog, disconnect the network, and translate a short Russian paragraph into
Chinese: the output streams, is in Chinese, and pressing Ctrl-C mid-way stops it at once.

**Acceptance Scenarios**:

1. **Given** no model is installed, **When** the user lists the model catalog, **Then** each model
   is shown with its name, download size, memory it needs, the languages it is recommended for,
   whether it is recommended for this device, and its license.
2. **Given** the catalog is available, **When** the user installs a model, **Then** it is
   downloaded with visible progress, verified against its published checksum, and becomes the
   active model if no other model was active.
3. **Given** a model download was interrupted, **When** the user runs the same install again,
   **Then** the download continues from where it stopped instead of starting over.
4. **Given** an active model, **When** the user translates `Я читаю книгу в библиотеке.` into
   Chinese, **Then** the source is detected as Russian, the Chinese translation appears
   progressively, and only the translation is printed (no explanations or quotes around it).
5. **Given** an active model, **When** the user translates a text with several paragraphs,
   **Then** the paragraph breaks are kept in the translation.
6. **Given** a translation is in progress, **When** the user presses Ctrl-C, **Then** output stops
   within one second, the partial translation stays on screen marked as cancelled, and the
   program exits with a distinct "cancelled" status.
7. **Given** no model is installed, **When** the user asks for a translation, **Then** the tool
   says that translation needs a language model and how to install one, exits with a distinct
   "model needed" status, and dictionary lookups keep working unchanged.
8. **Given** the source language is the same as the requested target, **When** the user
   translates, **Then** the tool says so instead of producing a "translation".
9. **Given** the network is disabled, **When** the user translates with an installed model,
   **Then** the translation works and no network connection is attempted.

---

### User Story 2 - Understand a word in context (Priority: P2)

A learner meets a word they do not understand in a sentence. They ask the tool to explain the
word, optionally pasting the sentence it appeared in. They first see the dictionary entries
immediately (as in feature 001), then an explanation written by the model that is based on
those entries: the base form, part of speech, pronunciation, what the word means in this
sentence, its main senses, a few example sentences with translations, and grammar or usage notes.

**Why this priority**: This is the learner-oriented feature that combines the dictionary with the
model and makes the app more than a translator. It depends on the model management from story 1
but not on translation itself.

**Independent Test**: With a model and a Russian dictionary installed, ask for an explanation of
`книгами` with the context `Он пришёл с книгами.` and check that the dictionary entry for `книга`
appears first and the explanation names `книга` as the base form, gives the meaning in that
sentence, and is written in the user's chosen explanation language.

**Acceptance Scenarios**:

1. **Given** a model and dictionaries are installed, **When** the user asks to explain a word,
   **Then** the matching dictionary entries are shown immediately, before the model's
   explanation starts.
2. **Given** the same, **When** the explanation completes, **Then** it contains the base form,
   part of speech, and at least one sense; pronunciation, meaning in context, examples with
   translations, and grammar/usage notes are shown when the model provides them.
3. **Given** a context sentence is supplied, **When** the explanation completes, **Then** it
   includes the meaning of the word in that sentence.
4. **Given** the word has dictionary entries, **When** the model explains it, **Then** the
   explanation is based on those entries (the dictionary senses are given to the model as
   reference), so it does not contradict the dictionary for basic meanings.
5. **Given** the model's answer cannot be read as a structured explanation even after one
   retry, **When** the explanation completes, **Then** the model's text is shown as plain text,
   labelled as unstructured, instead of an error.
6. **Given** no model is installed, **When** the user asks to explain a word, **Then** the
   dictionary entries are shown and the tool states that the AI explanation needs a language
   model.
7. **Given** the word is not in any installed dictionary, **When** the user asks to explain it,
   **Then** the model still explains it and the result is marked as not backed by a dictionary.
8. **Given** an explanation is in progress, **When** the user presses Ctrl-C, **Then** it stops
   within one second.

---

### User Story 3 - Manage models and memory (Priority: P2)

A user with a weak laptop or a powerful workstation wants control over which model is used. They
can see installed models, switch the active one, remove models to free disk space, and (on
desktop) use a model file they already have. The tool protects them from loading a model their
machine cannot hold, and from keeping it in memory when it is not needed.

**Why this priority**: Needed to make story 1 safe and practical on varied hardware, and it is
the base for the phone version. Story 1 works with just one recommended model, so this story can
follow.

**Independent Test**: Import a local model file, make it active, translate with it, then simulate
a machine with too little free memory and check that loading is refused with an explanation; then
remove the model and check the disk space is freed.

**Acceptance Scenarios**:

1. **Given** models are installed, **When** the user lists them, **Then** each shows its name,
   size on disk, memory needed, whether it is active, and where it came from (catalog or file).
2. **Given** two models are installed, **When** the user makes the other one active, **Then** the
   next translation uses it.
3. **Given** a model file on disk in the supported format, **When** the user imports it on
   desktop, **Then** it is checked (readable, supported format, not truncated), listed with its
   size and memory estimate, and can be made active; an invalid file is rejected with a reason
   and nothing is added.
4. **Given** the free memory is clearly below what the model needs, **When** the model is about
   to be loaded, **Then** loading is refused with a message stating the memory needed and
   available and suggesting a smaller model.
5. **Given** the free memory is only slightly below the comfortable amount, **When** the model is
   about to be loaded, **Then** the user is warned and loading proceeds (or can be refused by the
   user); the user can explicitly override a refusal.
6. **Given** a model is loading, **When** the user cancels, **Then** loading stops promptly and
   memory is released.
7. **Given** an interactive translation session where the model stays loaded between requests,
   **When** no request arrives for the idle period, **Then** the model is unloaded and loaded
   again on the next request; the user can also unload it on demand.
8. **Given** a model is removed, **When** the user lists models, **Then** it is gone, its files
   are deleted, and if it was active the tool reports that no model is active.
9. **Given** an updated version of an installed catalog model is published, **When** the user
   lists the catalog, **Then** the update is shown and can be installed.

---

### User Story 4 - Compare models and prompts with an evaluation report (Priority: P3)

The maintainer (or a curious user) wants to know how well a model translates between the three
languages and explains words, to choose default models and to check that changes to the
instructions given to the model do not make things worse. They run an evaluation command on the
active model and get a readable report.

**Why this priority**: Needed to pick and justify default models and to protect quality over
time, but not needed by everyday users.

**Independent Test**: Run the evaluation on an installed model and check that a report is written
containing, for each test item, the input, the output, timing, and automatic checks (output in the
right language, explanation readable as structured), plus a summary.

**Acceptance Scenarios**:

1. **Given** an active model, **When** the user runs the evaluation, **Then** a fixed set of
   sentences (all six language directions) and words (all three languages) is processed and a
   report is written to a file the user can open.
2. **Given** the report, **When** the user reads it, **Then** it shows per item the input, the
   output, time to first output and total time, whether the output is in the target language,
   and (for words) whether the explanation was structured, plus a summary per direction.
3. **Given** two reports for different models, **When** the user compares them, **Then** they use
   the same items in the same order so they can be compared side by side.
4. **Given** the evaluation is running, **When** the user cancels it, **Then** it stops and the
   report for the items done so far is still written.

---

### Edge Cases

- Empty or whitespace-only text → usage error, no model is loaded.
- Very long text (beyond what the model can handle in one go) → the text is translated in parts
  (by paragraph) and the result is joined in order; a text beyond the overall size limit is
  rejected with the limit stated.
- Mixed-language input (e.g. Russian with Chinese words) → the dominant language is used as
  source; the user can state the source language explicitly.
- Target language not given → a default target from settings is used (e.g. a Russian speaker's
  default is Russian; if the source already is that language, English).
- Model file deleted or corrupted outside the app → loading fails with a clear message and the
  model is shown as broken in the list; dictionary lookup still works.
- Model produces output in the wrong language or repeats endlessly → output is limited in length
  relative to the input; the eval report flags wrong-language output.
- Disk full during model download → download stops with a clear message; the partial file is
  kept for resuming when space is freed.
- Download of a multi-gigabyte model on a slow connection → progress shows size, speed and
  remaining time; it can be cancelled and resumed later.
- A second command tries to use the model while another is generating (two terminals) → each
  process works independently if memory allows; otherwise the memory check refuses the second.
- Ctrl-C pressed twice → the second press exits immediately.
- Output piped to another program → only the translation text is written to standard output;
  progress and status go elsewhere, so the output can be used in scripts.

## Requirements *(mandatory)*

### Functional Requirements

**Model catalog and installation**

- **FR-001**: The system MUST offer a curated catalog of language models, each with: name,
  version, download size, memory needed, supported/recommended languages, recommended device
  class (desktop, phone), license, and a published checksum.
- **FR-002**: Users MUST be able to install a catalog model with progress display, resumable
  download, checksum verification before use, and cancellation (same guarantees as dictionary
  installation in feature 001).
- **FR-003**: The catalog listing MUST mark which models are recommended for the current device,
  based on its total memory.
- **FR-004**: Users MUST be able to list installed models, choose the active model, and remove a
  model (deleting its files).
- **FR-005**: On desktop, users MUST be able to import a model file they already have; the file is
  validated before it is listed and is never modified.
- **FR-006**: Models MUST never be bundled with the application; they are only obtained by an
  explicit user action (constitution I).

**Loading and memory**

- **FR-007**: A model MUST be loaded only when it is first needed (a translation or explanation),
  never at startup.
- **FR-008**: Before loading, the system MUST estimate the memory the model needs (including its
  working memory for the text length used) and compare it with the memory currently available:
  refuse when clearly insufficient, warn when tight, proceed otherwise. Users MUST be able to
  override a refusal explicitly.
- **FR-009**: Loading MUST show progress and be cancellable; cancelling releases the memory.
- **FR-010**: In a long-running session the model MUST be unloaded after a configurable idle
  period and on explicit request, and reloaded transparently when needed again.

**Translation**

- **FR-011**: Users MUST be able to translate text between any two of Chinese, English and
  Russian (six directions).
- **FR-012**: The source language MUST be detected automatically unless the user states it; the
  target language is taken from the request or from settings.
- **FR-013**: Translated text MUST be shown progressively as it is produced; in scripting (JSON)
  mode the final result MUST also be available as one complete object.
- **FR-014**: The translation output MUST contain only the translation (no added commentary,
  labels or quotation marks) and MUST keep paragraph breaks.
- **FR-015**: Texts longer than the model can process at once MUST be translated in consecutive
  parts and joined in order; an overall size limit MUST be stated when exceeded.
- **FR-016**: Users MUST be able to translate text given as an argument, from standard input, and
  interactively (one request after another with the model kept loaded).

**Word explanation**

- **FR-017**: Users MUST be able to request an explanation of a word or short phrase, optionally
  with a context sentence and an explanation language.
- **FR-018**: The explanation MUST first show the dictionary entries for the word (feature 001
  lookup, including inflected forms), and MUST give those entries to the model as reference.
- **FR-019**: A completed explanation MUST be structured into: base form, part of speech,
  pronunciation, meaning in context (if a context was given), senses, examples with
  translations, and grammar/usage notes; base form, part of speech and at least one sense are
  required, the other parts are optional.
- **FR-020**: If the model output cannot be read as a structured explanation, the system MUST
  retry once with stricter settings and, if that fails, show the raw text labelled as
  unstructured.
- **FR-021**: An explanation for a word with no dictionary entries MUST be marked as not backed by
  a dictionary.

**Graceful degradation, cancellation and privacy**

- **FR-022**: With no model installed or active, translation MUST fail with a clear "model
  needed" message and a distinct exit status; explanation MUST still show dictionary entries; all
  feature 001 commands MUST keep working (constitution III).
- **FR-023**: Every long-running operation (download, load, translation, explanation,
  evaluation) MUST be cancellable; generation MUST stop within one second of cancellation.
- **FR-024**: Translation, explanation and evaluation MUST NOT make any network connection; the
  only network access in this feature is a model catalog refresh or download that the user
  starts (constitution I).
- **FR-025**: Completed translations and explanations MUST be saved in the local history and be
  markable as favorites, like dictionary lookups; the existing history setting and the per-command
  "no history" option apply to them. Cancelled requests are not saved.

**Evaluation**

- **FR-026**: Users MUST be able to run an evaluation of the active model on a fixed, versioned
  set of sentences (covering all six directions) and words (all three languages), producing a
  report file with per-item input, output, timings and automatic checks, and a per-direction
  summary.
- **FR-027**: The evaluation report MUST record the model, its version, the evaluation set version
  and the version of the instructions given to the model, so reports can be compared.

**Interface**

- **FR-028**: All capabilities of this feature MUST be available from the command-line tool, with
  the same output conventions as feature 001 (human-readable by default, stable JSON on request,
  stable exit codes, status messages separate from results).
- **FR-029**: Settings MUST include the default target language, the explanation language, the
  idle unload period, and the active model.

**Research outcomes required before planning is fixed**

- **FR-030**: The research phase MUST establish, by measurement, that local inference works on
  desktop Linux and macOS, and on an Android emulator (it builds for arm64, loads a phone-class
  model within the memory a 6–8 GB phone leaves to an app, and translates). The emulator was
  configured with 3.5 GB, because a 6–8 GB emulator does not fit next to the desktop session on
  the 16 GB development machine (research R3); a real 6–8 GB phone is checked in feature 005.
  It MUST choose the default models for desktop and phone, recording desktop quality and speed numbers; phone speed
  is estimated, since emulator speed is not representative, and is measured on a real phone in
  feature 005.

### Key Entities

- **Model catalog item**: a downloadable model offered by the project: name, version, file size,
  memory needed, languages, recommended device class, license and attribution, checksum, download
  location.
- **Installed model**: a model available on the device: origin (catalog or imported file), file
  location, size, memory estimate, whether it is active, status (ready, broken, update
  available).
- **Translation request / result**: source text, source language (detected or given), target
  language, produced text, whether it completed or was cancelled, timings.
- **Explanation request / result**: word, optional context sentence, explanation language, the
  dictionary entries used, and either a structured explanation (base form, part of speech,
  pronunciation, meaning in context, senses, examples with translations, grammar/usage notes) or
  unstructured text; whether it was backed by a dictionary.
- **History item (extended)**: the feature 001 history now also holds translations (source
  text, languages, result) and explanations (word, context, result), each markable as favorite.
- **Evaluation set / report**: a versioned list of test sentences and words; a report recording
  model, versions, per-item outputs, timings and checks, and summaries.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: A new user goes from "no model" to a first translation with at most 3 commands
  (excluding download time).
- **SC-002**: On a typical laptop with the recommended desktop model already loaded, the first
  translated words of a one-sentence request appear within 2 seconds; including loading the model
  from disk, within 15 seconds.
- **SC-003**: Cancelling stops visible output within 1 second in 100% of tested cases, and the
  tool is immediately usable again.
- **SC-004**: With the recommended desktop model, at least 95% of evaluation sentences in every
  one of the six directions come out in the target language, and a bilingual reviewer rates at
  least 80% of a 30-sentence sample per direction as understandable and faithful.
- **SC-005**: With the recommended desktop model, at least 90% of evaluation words get a
  structured explanation (no fallback to plain text), and none of those contradicts the
  dictionary's first sense.
- **SC-006**: Loading is never attempted when the memory check finds the model clearly does not
  fit (verified across simulated memory levels), and no out-of-memory crash occurs in the test
  scenarios.
- **SC-007**: With the network disabled, translation, explanation and evaluation all work, and no
  network connection is attempted during them (verified by monitoring).
- **SC-008**: On an Android emulator with no more memory than a 6–8 GB phone leaves to an app
  (3.5 GB, research R3), the recommended phone model loads, stays within the memory limit
  together with the program, and completes the evaluation sentences in the target language.
  (Readable speed on a real phone — at least 5 words per second for English output — is
  verified in feature 005.)

## Assumptions

- The interface for this feature is the command-line tool; the desktop GUI (feature 004) and the
  phone app (feature 005) reuse the same behavior later. The home server (feature 003) is out of
  scope here.
- Models are general-purpose instruction-following language models in the widely used format of
  local inference tools, about 1.5–4 billion parameters and 4-bit compressed (about 1–3 GB);
  larger models may be imported on desktop at the user's risk.
- Catalog models are downloaded from their publishers' public hosting (where the model files
  are already published) rather than re-hosted by the project; the catalog itself is published
  with the project's releases like the dictionary catalog. Only models whose license allows use
  and redistribution of the files are listed, with their license shown.
- Model output is not deterministic; quality is checked by structural automatic checks and the
  evaluation report, never by exact text (constitution V).
- Translation length: requests up to about 10,000 characters are supported by splitting into
  paragraphs; longer input is rejected with the limit stated.
- The default target language is English unless set otherwise; the default explanation
  language is English unless set otherwise.
- The idle unload period default is 5 minutes.
- Each command-line invocation is its own process: a one-off translation loads the model, uses
  it and exits; only the interactive mode keeps it loaded across requests.
- Typical laptop for SC-002: 4+ cores, 16 GB memory, no dedicated GPU required (Apple Silicon
  uses its built-in GPU when available).
