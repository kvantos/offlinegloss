# Feature Specification: More Model Choices — Larger Models and Dedicated Translation Models

**Feature Branch**: `007-model-choices`

**Created**: 2026-12-09

**Status**: Draft

**Input**: User description: "More model choices for local translation. (1) Dedicated
translation models: support translation-only models such as MADLAD-400 3B (Google, Apache-2.0,
T5 encoder-decoder, 400+ languages, runs in llama.cpp via its encoder-decoder support) as the
model used by `translate`, separately from the general model that `explain` needs
(translation-only models cannot produce structured word explanations). Users pick a translation
model and an explanation model independently; MADLAD-400 3B is offered in the catalog if it
passes the eval. (2) Larger models for bigger machines: the catalog today only has 2–4B models
chosen for a slow 16 GB laptop; offer larger tiers for desktops and Macs with 8–16 GB and more
(e.g. 8–12B general models), recommended by the machine's available memory (and Apple
Silicon/GPU where relevant), so users with plenty of memory get better quality. Defaults stay
fast; larger models are opt-in with clear memory and speed expectations. The eval command
compares models (including a translation-only model, which has no explanation part). Context:
feature 002 (local LLM) is done; Tower+ (CC-BY-NC-SA) and NLLB-200 (CC-BY-NC) are not catalog
candidates because of non-commercial licenses; NLLB/M2M-100 do not run in llama.cpp."

## Clarifications

### Session 2026-12-10

- Q: The constitution excluded "machine-translation engines other than LLMs". Amend it to
  allow translation-only models run by the existing local engine, or drop dedicated
  translation models from this feature? → A: Amend (constitution 1.1.0): translation-only
  models are allowed when they run through the same local inference engine; no second engine
  or runtime.
- Q: Offer models for 32 GB machines? → A: No. The catalog stops at the 16 GB tier for now;
  models that need more can still be imported. Apple Silicon speed figures ship as estimates and
  the maintainer measures them on a Mac after the first release.
- Q: How should a user who reads Chinese with one model and Russian/English with another switch
  between them? → A: Per-language model rules: the user assigns an installed model to a language
  (e.g. Chinese → Qwen3.5 4B); requests that involve that language use it automatically, others
  use the usual translation/general model (User Story 4).
- Q: Catalog notes? → A: Catalog models may carry a one-line note shown to users: MADLAD-400
  ("a bit weaker for Russian and Chinese; good as a backup"), Qwen3.5 4B ("strong for Chinese").

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Better quality on a machine with more memory (Priority: P1)

A user translates on a desktop or Mac with 16 GB of memory or more. Feature 002's catalog only
offers small models chosen to be fast on a slow laptop. The user opens the model catalog, sees
which larger models fit this machine, how much memory each needs and roughly how fast it will
be here, installs one and uses it for translations and explanations. A user on an 8 GB machine
sees only models that fit there.

**Why this priority**: it is the largest quality gain for the least change. It uses the
translation and explanation behavior that already exists, and only adds catalog entries and a
better recommendation, so it can ship on its own.

**Independent Test**: On a 16 GB machine, list the catalog: at least one larger model is marked
as suitable for this machine with its memory need and speed expectation. Install it, make it
active, translate a sentence and explain a word. On a simulated 8 GB machine, the same catalog
marks no model whose memory need does not fit.

**Acceptance Scenarios**:

1. **Given** a desktop with 16 GB of memory, **When** the user lists the model catalog,
   **Then** models are grouped or labelled by size tier, each shows the memory it needs and a
   speed expectation for this kind of machine, and the larger models that fit are marked as
   suitable while the fast default stays marked as the recommended default.
2. **Given** a machine with 8 GB of memory, **When** the user lists the catalog, **Then** no
   model that would be refused or warned about by the memory check at load time is marked as
   suitable for this machine.
3. **Given** a larger model is installed and active, **When** the user translates and explains,
   **Then** both work exactly as with the default model (same commands, same output format).
4. **Given** a user installs a larger model on a machine where it will be slow, **When** the
   install starts, **Then** the user is told the expected speed (for example "slow on this
   machine: about N words per second") before the download begins, and can still proceed.

---

### User Story 2 - Use a dedicated translation model for translations (Priority: P2)

A user wants better or faster sentence translation than a general model gives, so they install
a translation-only model from the catalog (MADLAD-400 3B) and set it as their translation
model. From then on, translations use it, while word explanations keep using their general
model, because a translation-only model cannot explain words.

**Why this priority**: it lets users pick the best tool for each job and opens the catalog to
strong permissively licensed translation models. It depends on new kinds of models being
supported, so it comes after Story 1.

**Independent Test**: With a general model active, install the dedicated translation model and
set it as the translation model. A translation names the translation model; an explanation
names the general model. Removing the translation model makes translations fall back to the
general model with a notice.

**Acceptance Scenarios**:

1. **Given** a general model is active and a translation-only model is installed, **When** the
   user sets the translation-only model as their translation model and translates a sentence,
   **Then** the translation is produced by the translation-only model and the output names it.
2. **Given** the same setup, **When** the user asks for a word explanation, **Then** the
   explanation is produced by the general model, as before.
3. **Given** only a translation-only model is installed, **When** the user asks for a word
   explanation, **Then** the dictionary entries are shown and the user is told that
   explanations need a general model, with how to get one (no attempt is made with the
   translation-only model).
4. **Given** a translation-only model is the only installed model, **When** the user translates,
   **Then** it is used without any further setup.
5. **Given** the user tries to make a translation-only model their explanation model, **When**
   they do so, **Then** it is refused with a clear message.
6. **Given** a translation-only model is the translation model, **When** the user translates a
   long text, an interactive session, or input from a script, **Then** the same guarantees as in
   feature 002 hold: progressive output, cancellation within 1 second, idle unload, translation
   history, and no network access.

---

### User Story 4 - Pick the model by language automatically (Priority: P2)

A learner works with Chinese and with Russian and English. The eval showed that one model is
better for Chinese (Qwen3.5 4B) and another for Russian and English (Gemma 4 E2B). The user
assigns Qwen3.5 4B to Chinese once. From then on, any translation from or into Chinese and any
explanation of a Chinese word uses Qwen3.5 4B, and everything else keeps using Gemma, without
switching models by hand, including within one interactive session.

**Why this priority**: it lets users get the best installed model for each language with no
extra steps. It builds on the model roles of Story 2, so it comes after it; it is independent of
the evaluation comparison (Story 3).

**Independent Test**: With two general models installed, one active, assign the other to
Chinese. `ru → zh` and `zh → en` translations and an explanation of a Chinese word name the
assigned model; `ru → en` and an explanation of a Russian word name the active model. Remove the
rule and everything uses the active model again.

**Acceptance Scenarios**:

1. **Given** a model is assigned to Chinese, **When** the user translates from or into Chinese,
   **Then** the assigned model is used and named in the output.
2. **Given** the same rule, **When** the user translates between Russian and English, **Then**
   the usual translation/general model is used.
3. **Given** the same rule and a general model assigned, **When** the user asks for an
   explanation of a Chinese word, **Then** the assigned model explains it.
4. **Given** a translation-only model is assigned to a language, **When** the user asks for an
   explanation of a word in that language, **Then** the general model is used (translation-only
   models never explain).
5. **Given** an interactive translation session, **When** consecutive requests need different
   models, **Then** the session switches models between requests (only one in memory), telling
   the user which model it loads.
6. **Given** both languages of a request have rules naming different models, **When** the user
   translates, **Then** the source language's rule wins, and this is documented.
7. **Given** the assigned model is removed or broken, **When** a request matches the rule,
   **Then** the usual model is used with a one-line notice.
8. **Given** the user names a model explicitly for one request, **When** the request runs,
   **Then** the explicit model is used regardless of rules.

---

### User Story 3 - Compare models with the evaluation (Priority: P3)

A user (or the maintainer choosing catalog defaults) runs the evaluation for several models,
including a translation-only one, and gets one comparison: per direction, the target-language
rate and speed of each model side by side, and the explanation results for the models that can
explain.

**Why this priority**: it is how catalog decisions in Stories 1 and 2 are justified, and how
users judge whether a larger model is worth it on their machine, but the per-model reports from
feature 002 already allow a manual comparison.

**Independent Test**: Run the evaluation with a general model and with a translation-only
model, then ask for a comparison of the two reports: one table shows both models per direction;
the explanation section shows "not supported" for the translation-only model.

**Acceptance Scenarios**:

1. **Given** a translation-only model, **When** the user runs the evaluation with it, **Then**
   only the translation items run, and the report states that word explanations are not
   supported by this model (not as failures).
2. **Given** two or more evaluation reports for the same evaluation set version, **When** the
   user asks for a comparison, **Then** a single report shows each model's target-language rate,
   first-response time and speed per direction, and structured-explanation rate per language
   where applicable, side by side.
3. **Given** reports for different evaluation set versions, **When** the user asks for a
   comparison, **Then** it is refused with the reason.

---

### Edge Cases

- The chosen translation model is removed, broken or missing: translations fall back to the
  general model with a one-line notice; if there is no general model either, the user is told a
  model is needed (as in feature 002).
- A translation-only model does not support the requested language pair or the detected source
  language: the request is refused with the languages it supports, or (if the user did not state
  a model explicitly) the general model is used with a notice.
- The text is longer than the translation-only model can handle at once: it is split into
  smaller pieces (sentences rather than paragraphs if needed) and the pieces are translated in
  order, as in feature 002.
- A user imports their own translation-only model file on desktop: it is recognized as
  translation-only and can only be chosen for translation.
- The machine has a GPU or Apple Silicon: speed expectations reflect it where the program uses
  it; otherwise the CPU expectation is shown.
- Total memory is large but available memory is low at load time: the catalog marks suitability
  by total memory, and the load-time memory check (feature 002) still warns or refuses.
- An interactive session switches between a translation model and (for explanations, in a later
  GUI) a general model: only one model is held in memory at a time (FR-019).
- A catalog update removes or replaces a model that is the user's translation or explanation
  model: the installed copy keeps working; the catalog shows it as no longer offered.

## Requirements *(mandatory)*

### Functional Requirements

**Catalog and recommendation**

- **FR-001**: The catalog MUST include, in addition to feature 002's models, larger general
  models for machines with more memory, so that there is at least one suitable general model for
  each of these machine sizes: 8 GB and 16 GB of total memory. The catalog offers no model that
  needs more than a 16 GB machine; such models can still be imported (002 import).
- **FR-002**: Every catalog model MUST state its kind: general (translation and explanation) or
  translation-only.
- **FR-003**: The catalog listing MUST show, for the current machine, whether each model is
  suitable (fits with the margin the memory check needs), which model is the recommended
  default, and a speed expectation (fast / usable / slow, with an approximate words-per-second
  figure) for this kind of machine. When the default does not suit this machine (e.g. an 8 GB
  desktop), the most preferred suitable general model is marked as recommended instead.
- **FR-004**: A model MUST NOT be marked suitable for a machine if the load-time memory check of
  feature 002 would refuse or warn about it on that machine with nothing else running.
- **FR-005**: The recommended defaults MUST stay the fast models chosen in feature 002 unless the
  evaluation (Story 3) shows a different model is both better and meets feature 002's speed
  target (SC-002 of feature 002) on the reference machine for that tier.
- **FR-006**: Before downloading a model that is expected to be slow on this machine, the user
  MUST be told the expected speed and size, and can proceed; in scripts the download proceeds
  with the information printed.
- **FR-007**: Only models whose license allows use and redistribution of the files without a
  non-commercial restriction are listed in the catalog (feature 002's rule), with license and
  attribution shown.

**Translation and explanation models**

- **FR-008**: Users MUST be able to choose a translation model separately from the general
  model; when no translation model is chosen, translations use the general model (feature 002
  behavior is unchanged).
- **FR-009**: Explanations MUST always use a general model; a translation-only model MUST NOT
  be selectable for explanations.
- **FR-010**: When the only installed model is translation-only, translation MUST work without
  extra setup, and explanation MUST show the dictionary entries and say that a general model is
  needed.
- **FR-017**: Users MUST be able to assign an installed model to a language (Chinese, English
  or Russian) and remove that assignment. A request that involves an assigned language uses that
  model: for translation the source language's rule first, then the target language's; for
  explanation the word's language. A model named explicitly for a request always wins; a request
  with no matching rule uses the translation/general model as before.
- **FR-018**: A translation-only model assigned to a language MUST be used only for
  translations; explanations of words in that language use the general model.
- **FR-019**: When a rule's model is missing or broken, the request MUST fall back to the usual
  model with a one-line notice. An interactive session MUST switch models between requests when
  the rule demands it, holding at most one model in memory and saying which model it loads.
- **FR-020**: A catalog model MAY carry a one-line note on its quality (a strength or a known
  limit, from the evaluation); it MUST be shown when the user installs the model or chooses it.
- **FR-011**: Translation output MUST name the model that produced it, and the translation
  history (feature 002) MUST record it.
- **FR-012**: Translation with a translation-only model MUST keep every translation guarantee of
  feature 002: source language detection, all six directions among Chinese, English and
  Russian, progressive output (or one complete result in scripting mode), cancellation, long
  text splitting, interactive sessions with idle unload, memory check before loading, and no
  network access.
- **FR-013**: Users MUST be able to import their own translation-only model file on desktop; it
  is validated, recognized as translation-only, and never modified (as feature 002's import).
- **FR-014**: The catalog MUST offer the translation-only model MADLAD-400 3B only if it passes
  this feature's quality gate (SC-004); otherwise it is documented as evaluated and not offered.

**Evaluation**

- **FR-015**: The evaluation MUST run translation-only models on the translation items only and
  report word explanations as "not supported" for them, not as failures.
- **FR-016**: Users MUST be able to combine two or more evaluation reports of the same evaluation
  set version into one side-by-side comparison (per direction: target-language rate, first
  response time, speed; per word language: structured rate where supported), in human-readable
  and machine-readable form.

### Key Entities

- **Catalog model** (extends feature 002): adds kind (general or translation-only), size tier,
  and speed expectations for reference machine classes (CPU-only laptop, Apple Silicon); a
  translation-only model also lists the languages it supports.
- **Model roles** (user settings): the general model (feature 002's active model, used for
  explanations and, by default, for translations), an optional translation model, and optional
  per-language rules (language → installed model).
- **Evaluation comparison**: a document built from two or more evaluation reports of the same
  set version, holding per-model, per-direction and per-language figures side by side.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: On a machine with 16 GB of memory, the catalog marks at least one general model
  larger than the desktop default as suitable, and on 8 GB and 16 GB machines (real or
  simulated) no model marked suitable is refused or warned about by the memory check at load.
- **SC-002**: The larger general model offered for 16 GB machines does at least as well as
  the desktop default of feature 002 on the evaluation (at least 95% in the target language in
  every direction, at least 90% structured explanations), and a bilingual reviewer, comparing its
  translations side by side with the default's on the evaluation sentences, judges it at least as
  good overall.
- **SC-003**: Speed expectations shown in the catalog are within a factor of 2 of the speed
  measured by the evaluation on the CPU reference laptop. Apple Silicon figures ship marked as
  estimates and are checked against a measurement after the first release.
- **SC-004**: With MADLAD-400 3B as the translation model, at least 95% of evaluation sentences
  in every direction come out in the target language; a bilingual reviewer, after a side-by-side
  review of the evaluation sentences against the desktop default, accepts it as a backup
  translation model, and its catalog note states the weaknesses found; on the reference laptop
  its first translated words appear within 2 seconds once loaded.
- **SC-005**: Switching the translation model takes one command, and after it, 100% of
  translations name the translation model and 100% of explanations name the general model.
- **SC-006**: With the network disabled, translation with a translation-only model and with a
  larger general model works, and no network connection is attempted (as feature 002, SC-007).
- **SC-007**: A comparison of three evaluation reports (desktop default, a larger general model,
  MADLAD-400 3B) is produced with one command and shows every direction for all three and the
  explanation results for the two general models.
- **SC-008**: With a model assigned to Chinese, every translation from or into Chinese and every
  explanation of a Chinese word (by a general model) in a test run of at least 10 mixed requests
  names the assigned model, every other request names the usual model, and an interactive session
  switches between them without being restarted.

## Assumptions

- Builds on feature 002 (model catalog, install, memory check, translate, explain, eval,
  history) without changing its commands' behavior when the new options are not used.
- MADLAD-400 3B can run with the project's existing local inference engine; the research
  phase verifies this, measures memory and speed, and
  converts or pins a trustworthy model file. If it cannot run reliably, Story 2 ships the
  translation-model setting and import support, and the catalog entry is dropped (FR-014).
- Model size tiers refer to total machine memory: about 8 GB and 16 GB; nothing larger is in
  the catalog in this feature. Larger general models are roughly 4–9 billion parameters, 4-bit
  compressed (about 5–6 GB files).
- Speed on desktops without Apple Silicon is limited by the CPU: larger models are expected to be
  2–4 times slower than the defaults there, which is why they are opt-in. Using a discrete GPU
  on Linux is out of scope for this feature (a possible later feature).
- Reference machines: the 4-core, 16 GB laptop of feature 002 (CPU only) and an Apple Silicon Mac
  with 16 GB; if no real Apple Silicon Mac is available, its speed expectation is marked as an
  estimate.
- Phones (feature 005) keep the small phone default; larger tiers are for desktops.
- The command-line tool is the interface, as in feature 002; the GUI follows in feature 004.
- Models with non-commercial licenses (Tower+, NLLB-200) and models that cannot run in the local
  engine (NLLB-200, M2M-100) are not catalog candidates; users can still import compatible files
  on desktop at their own discretion, or run other models on their own server once feature 003
  exists.
- Dedicated translation models are allowed by constitution 1.1.0 (principle VI, amended
  2026-12-10) because they run through the same local inference engine as the general models;
  no second engine or runtime is added.
