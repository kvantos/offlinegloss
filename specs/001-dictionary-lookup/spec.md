# Feature Specification: Offline Dictionary Lookup (Core + CLI)

**Feature Branch**: `001-dictionary-lookup`

**Created**: 2026-12-06

**Status**: Draft

**Input**: User description: "First slice of OfflineGloss (roadmap 001, milestone M1 dictionary part):
a fully offline dictionary for Chinese, English and Russian usable from the command line. Users can
install dictionaries from a curated catalog of open-license dictionaries, import their own StarDict
dictionaries, and look up words in any of the three languages. Lookup understands Chinese
pinyin input and simplified/traditional characters, and Russian/English inflected forms (e.g.
'книгами' finds 'книга'). Lookups are kept in a local history; entries can be marked as favorites.
No language model is involved in this feature."

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Look up a word offline (Priority: P1)

A learner reading a Russian, Chinese or English text types a word into the command-line tool and
sees its dictionary entries (headword, pronunciation where available, part of speech, senses,
examples) from all installed dictionaries covering that language, without any network access.

**Why this priority**: This is the irreducible core of the product and the fallback for every
other mode (constitution principle III). Everything else builds on it.

**Independent Test**: With a small test dictionary installed and the network disabled, run a
lookup for a known headword and verify the entry is printed; run it for an unknown word and verify
a clear "not found" message with suggestions.

**Acceptance Scenarios**:

1. **Given** a Chinese–English dictionary is installed, **When** the user looks up `图书馆`,
   **Then** the entry with pinyin `tú shū guǎn` and English senses (e.g. "library") is shown.
2. **Given** a Russian dictionary with inflected forms is installed, **When** the user looks up
   `книгами`, **Then** the entry for `книга` is shown, marked as the base form of the query.
3. **Given** a Chinese dictionary is installed, **When** the user looks up `tushuguan` or
   `tu2 shu1 guan3`, **Then** the entry for `图书馆` is among the results.
4. **Given** a Chinese dictionary is installed, **When** the user looks up the traditional form
   `圖書館`, **Then** the same entry as for `图书馆` is shown.
5. **Given** a Russian dictionary is installed, **When** the user looks up `ёлка`, `елка` or
   `ЁЛКА`, **Then** the same entry is shown; likewise `кни́га` (with a stress mark) finds `книга`.
6. **Given** no dictionary contains the word or any headword starting with it, **When** the user
   looks it up, **Then** a "not found" message is shown along with up to 10 nearest headwords
   (headwords starting with the longest leading part of the query that has any match).
   Examples: `библиотекарша` (not in dictionaries) → suggests `библиотекарь`; the typo `книгв`
   → suggests `книга`.
7. **Given** the user wants machine-readable output, **When** they request JSON output, **Then**
   the same results are printed as JSON with a stable structure.

---

### User Story 2 - Install dictionaries from the curated catalog (Priority: P1)

A user lists the available open-license dictionaries for zh/en/ru, installs the ones they want,
and later lists, disables or removes them. Each dictionary shows its languages, size, source and
license. Downloads can be resumed after interruption and are verified for integrity.

**Why this priority**: Without dictionary data, lookup has nothing to show. Shares P1 with Story
1; Story 1 can be tested with a bundled test fixture, so the two stories are independent.

**Independent Test**: Run the catalog listing, install one dictionary, interrupt and resume the
download, then verify that it appears as installed and that a lookup uses it.

**Acceptance Scenarios**:

1. **Given** network access, **When** the user lists the catalog, **Then** each dictionary is
   shown with id, name, language pair, download size, license and installed status.
2. **Given** a download is interrupted, **When** the user runs install again, **Then** it
   continues where it stopped instead of restarting.
3. **Given** a downloaded file fails the integrity check, **When** installation finishes,
   **Then** the dictionary is not installed, the corrupt file is deleted and an error is shown.
4. **Given** a dictionary is installed, **When** the user disables it, **Then** lookups no longer
   include its entries until it is re-enabled; removing it deletes its data.
5. **Given** no network, **When** the user lists installed dictionaries or looks up words,
   **Then** everything works; only catalog listing and install report "offline".

---

### User Story 3 - Import my own StarDict dictionary (Priority: P2)

A user who already owns dictionaries in StarDict format (common in the Russian and Chinese
learner communities) imports them so they appear in lookups next to catalog dictionaries.

**Why this priority**: Very valuable for existing dictionary collections, but the product works
without it.

**Independent Test**: Import a small StarDict fixture and look up a headword from it.

**Acceptance Scenarios**:

1. **Given** a StarDict dictionary (`.ifo` + `.idx` + `.dict` or `.dict.dz`, optional `.syn`),
   **When** the user imports it by pointing at the `.ifo` file, **Then** it is listed as
   installed with the name and word count from the dictionary and can be looked up.
2. **Given** a StarDict dictionary with HTML or plain-text entries, **When** an entry is shown
   in the terminal, **Then** it is rendered as readable plain text (markup removed, line breaks
   kept).
3. **Given** an incomplete or corrupt set of files, **When** the user imports it, **Then** the
   import fails with a message naming the missing/invalid file and nothing is installed.
4. **Given** the user imports the same dictionary twice, **Then** they are asked to confirm
   replacement (or the second import is refused in non-interactive mode).

---

### User Story 4 - History and favorites (Priority: P3)

Every successful lookup is recorded locally with its time. The user can list recent lookups,
search them, star a word as a favorite, list favorites, delete single entries, clear the
history, and turn history recording off.

**Why this priority**: Supports learning and is needed by later GUI features, but is not
required for lookup itself.

**Independent Test**: Perform three lookups, list history, star one, list favorites, clear
history and verify that favorites survive clearing.

**Acceptance Scenarios**:

1. **Given** history is enabled, **When** the user looks up a word, **Then** it appears at the
   top of the history list with timestamp and language.
2. **Given** the same word is looked up again, **Then** the history shows it once, moved to the
   top, with an updated time and a lookup count.
3. **Given** a word is a favorite, **When** the user clears history, **Then** the favorite
   remains.
4. **Given** history recording is turned off, **When** the user looks up words, **Then** nothing
   new is recorded.

---

### Edge Cases

- Mixed-script or empty queries: empty input is rejected with usage help; mixed-script input is
  searched as-is in all languages.
- Query language is ambiguous (e.g. Latin-script pinyin vs. English word "tan"): results from
  all matching dictionaries are shown, grouped by dictionary, exact matches first.
- A Russian form that belongs to several lemmas (e.g. `стали` → `стать`, `сталь`): all candidate
  base forms are shown.
- Very large dictionaries (≥ 500,000 entries) must still meet the lookup-time criterion.
- Storage is full during install/import: the operation fails cleanly and leaves no partial
  dictionary.
- The data directory is missing or not writable: a clear error names the path.
- Two lookups run concurrently (e.g. two terminal windows): both succeed; history stays
  consistent.
- Catalog dictionary was updated upstream: the listing shows "update available"; updating
  replaces the old version only after the new one is verified.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: The system MUST look up words in Chinese, English and Russian using only locally
  stored data, with no network access.
- **FR-002**: Lookup MUST match, in this priority order: exact headword, normalized headword,
  variant (traditional/simplified or alternative spelling), inflected form → base form, pinyin
  (with or without tones/spaces), prefix. Prefix matches (headwords starting with the query) are
  returned only when no higher-priority match exists; if there are none either, the result is
  "not found" with suggestions (scenario 6).
- **FR-003**: Normalization MUST ignore letter case, Russian stress marks, the ё/е distinction,
  Unicode composition differences, and MUST treat simplified and traditional Chinese forms of the
  same entry as equivalent.
- **FR-004**: When a query matches an inflected form, the result MUST show the base form and
  indicate which form was matched.
- **FR-005**: Results MUST be grouped by dictionary in the user-defined dictionary order, and MUST
  include for each entry: headword, pronunciation (if available), part of speech (if available),
  senses, examples (if available), and the source dictionary name.
- **FR-006**: The system MUST support a "suggest" query returning up to N headwords starting with
  a given prefix, for use by interactive search later.
- **FR-007**: The system MUST offer human-readable and JSON output for lookup, suggest, history
  and dictionary listing.
- **FR-008**: The system MUST list a catalog of curated dictionaries covering at least zh↔en,
  ru↔en and monolingual/explanatory data for en, ru and zh where openly licensed sources exist,
  each with id, name, languages, version, download size, license and attribution.
- **FR-009**: Catalog installs MUST be resumable, MUST be verified against a published checksum
  before activation, and MUST never leave a half-installed dictionary.
- **FR-010**: Users MUST be able to list, enable/disable, reorder and remove installed
  dictionaries.
- **FR-011**: The system MUST import StarDict dictionaries (`.ifo`, `.idx`, `.dict`/`.dict.dz`,
  optional `.syn`) into the local dictionary store, converting markup to readable text.
- **FR-012**: The license and attribution of every installed dictionary MUST be viewable.
- **FR-013**: The system MUST record successful lookups (at least one result) in a local history
  (word, language, time, count), with list, search, delete-one and clear-all operations, and an
  on/off setting. Lookups that found nothing are not recorded.
- **FR-014**: Users MUST be able to mark/unmark entries as favorites and list favorites;
  favorites MUST survive clearing history.
- **FR-015**: All user data (settings, history, favorites, dictionaries) MUST be stored in the
  platform's standard per-user data/config locations, overridable by the user.
- **FR-016**: The system MUST NOT send any user query or history anywhere; the only network
  access in this feature is fetching the catalog and dictionary files.
- **FR-017**: The dictionary-building process for curated dictionaries MUST be reproducible from
  the documented upstream sources, so that anyone can rebuild and verify them.

### Key Entities

- **Dictionary**: an installed source of entries. Attributes: id, name, source languages, target
  languages, version, origin (catalog/imported), license, attribution, entry count, enabled flag,
  order position.
- **Catalog Item**: a downloadable dictionary offer: id, name, languages, version, size,
  checksum, download location, license, attribution.
- **Entry**: one headword in one dictionary: headword, alternate forms (e.g. traditional),
  pronunciation, part of speech, senses (each with gloss and optional examples).
- **Word Form**: maps an inflected or alternate written form to one or more entries.
- **History Item**: query text, detected language, first/last lookup time, count.
- **Favorite**: reference to an entry (dictionary + headword) or a free query, with time added.
- **Settings**: data location, history on/off, dictionary order and enabled flags, output
  preferences.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: With all curated zh/en/ru dictionaries installed, 95% of lookups return results in
  under 100 ms on a typical laptop (warm cache) and the first lookup after start in under 1 s.
- **SC-002**: In a test set of 100 common Russian inflected forms, at least 95 resolve to the
  correct base form.
- **SC-003**: In a test set of 100 common Chinese words queried by toneless pinyin, the intended
  word appears in the first 5 results for at least 90.
- **SC-004**: Every feature in this spec works with networking disabled, except catalog listing
  and install (verified by an automated offline test run).
- **SC-005**: An interrupted catalog download of any size resumes without re-downloading
  completed data, and a corrupted file is never activated (verified by tests).
- **SC-006**: A first-time user can go from nothing installed to a successful zh→en lookup with
  3 commands or fewer, following the README.

## Assumptions

- The interface for this feature is the command-line tool; the GUI comes in feature 004 and will
  reuse the same behavior.
- The curated catalog is published together with the project's releases; its initial sources
  are CC-CEDICT (zh→en) and Wiktionary-derived extracts from the English, Russian and Chinese
  Wiktionaries (including inflected forms). OpenRussian and BKRS are deferred (see research.md
  R1); zh↔ru coverage in v1 is therefore limited to what Wiktionary provides.
- Inflected-form matching relies on form lists provided by the dictionary data (no rule-based
  morphology engine); words missing from those lists fall back to prefix matching.
- Only StarDict import is in scope; DSL (ABBYY Lingvo) and MDict are later features.
- History is enabled by default and stored only on the device; it is never synced.
- Lookups are single-word or short-phrase; sentence translation is out of scope (feature 002).
- Typical laptop for SC-001: 4+ cores, SSD, 8 GB RAM.
