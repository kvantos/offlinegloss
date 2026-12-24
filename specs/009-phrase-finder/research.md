# Research: Phrase Finder

Each item: **Decision / Rationale / Alternatives considered**. Spike material (scripts, prompts,
model answers, scores): [spike/](spike/).

## S1. Spike: data and model (2026-12-18)

### Data

Measured on the pinned English Wiktionary extract of `dicts-20261207` and Open English WordNet
2026 edition ([spike/wikt_stats.py](spike/wikt_stats.py), [spike/oewn_stats.py](spike/oewn_stats.py),
[spike/register.py](spike/register.py)).

| | English Wiktionary (kaikki) | Open English WordNet 2026 |
|---|---|---|
| License | CC BY-SA 4.0 / GFDL | CC BY 4.0 (+ WordNet License) |
| Entries | 1,499,161 (senses 1,795,048) | 136,018 lemmas, 107,535 synsets |
| Synonyms | on 152,318 senses (8 %), 682,578 links | 44,975 synsets with 2+ words |
| Definitions / examples | every sense / 385,689 senses | every synset / 34,523 synsets |
| Register tags | informal 19,415, slang 28,908, colloquial 7,441, formal 857, archaic/obsolete/dated 77,725, vulgar/offensive/derogatory 16,579 | colloquialism 316, derogation 612, archaism 94 |
| Idioms, phrases, proverbs | `idiomatic` 12,766 senses; 6,819 entries of class `phrase` in `wikt-en-en` (proverbs included) | multi-word verbs 2,853, few idioms ("bite the bullet", "break the ice" missing) |
| Inflected forms | 958,548 form keys in `wikt-en-en` (issued → issue, went → go) | 4,473 irregular forms |

Synonyms of 30 common writing words (issue, address, important, help, problem, use, …):

- **Wiktionary**: unusable as a thesaurus. "problem" → only "rub"; "ask" → only "request"; "issue" →
  "offspring, sortie, sally …"; "bad" → 526 words including slang and jokes.
- **WordNet**: all 30 words have synonyms, grouped by sense in a sensible order: "issue" → *matter,
  subject, topic* / *issuance* / *publish, release*; "help" → *aid, assist, assistance*. Thin for a
  few: "problem" → *job, trouble*; "explain" → *explicate*.

Register from Wiktionary for WordNet words, given only when **every** current sense of the word in
that word class carries the mark: 1,390 informal, 1,455 dated, 320 offensive, 72 formal of
135,338 (2.4 %). Most synonyms will have register "unknown".

### Model

Gemma 4 E2B Q4_K_M (the recommended model of 002/008) through Ollama 0.40 on the reference laptop,
4 threads, temperature 0, JSON-schema output ([spike/run.py](spike/run.py)). Ollama runs the same
llama.cpp, so times are close to the own engine (008 R5). Gemma 4 E4B could not be loaded at the
time (3.6 GB free); it is left to `eval --only phrase`.

Round 1: 12 ideas, worked example with one result per kind. Round 2
([spike/run2.py](spike/run2.py)): stricter kind definitions, example with two per kind, the same 12
ideas plus 8 held out. Idioms, phrasal verbs and sayings were looked up in `wikt-en-en`: whole
expression, with "my/your/…" → "one's/someone's", then any shorter run of 2+ words that is an
idiomatic or multi-word entry ([spike/score.py](spike/score.py)).

| | Round 1 (12) | Round 2 (20) |
|---|---|---|
| Answers readable | 12/12 | 20/20 |
| Time per idea: median / max | 17.4 s / 21.2 s | 17.2 s / 23.0 s |
| Tokens generated: median | 178 | 224 |
| Results per idea | 3.9 | 4.7 |
| Idioms found in the dictionary | 10/12 | 12/13 |
| Phrasal verbs of the right shape (verb + particles) and found | 6/12 | 16/38 |
| Sayings given / real | 11 / ~3 | 1 / 0 |

Replacing one word in 6 sentences (round 1, [spike/scores-e2b-v1.txt](spike/scores-e2b-v1.txt)):
24 of 27 alternatives changed only the marked word; 7.2–7.7 s each. All three dropped ones were
good rewrites of the whole sentence ("Can you explain the report to me?"); one kept one is
ungrammatical ("Can you assist me understand the report?").

**Findings**

1. *The worked example sets the count.* With one result per kind in the example, the model gives
   one; with two, it gives two. Asking for "up to 3" in words is ignored.
2. *Small models make up sayings.* Round 1 gave a saying for 11 of 12 ideas, about 8 invented or
   plain sentences ("A gentle reminder is better than no reminder."). A strict definition stops
   that but leaves almost none: real sayings fit few ideas.
3. *Kinds are confused, not invented.* "Phrasal verbs" included idioms ("go back to the drawing
   board", "keep an eye on"), single words ("reboot", "clarify") and verb + object ("turn down an
   offer"). The expressions are real; only the label is wrong. Core can fix the label.
4. *A dictionary entry does not prove the meaning.* "poke the bear" was offered for "remind someone
   politely" (round 1) and exists. Meanings need the maintainer's rating (SC-005).
5. *Idioms are found by their core.* Wiktionary lists "from scratch", "back burner", "square one";
   the model says "start from scratch", "put something on the back burner". A shorter-run lookup
   finds them.
6. Speed is not a problem: 17 s median for an idea, 7.5 s for a replacement, against 40 s (SC-003).

## R1. Thesaurus source

**Decision**: Open English WordNet (2026 edition) for synonyms, definitions and examples, with
inflected forms and register marks from the English Wiktionary extract already pinned for the
dictionaries. Published as one catalog item `oewn-en`, CC BY-SA 4.0, attributing Open English
WordNet, Princeton WordNet and Wiktionary contributors.

**Rationale**: WordNet groups synonyms by sense, which is exactly what US1 shows; Wiktionary's
synonyms are too sparse and noisy (S1). Wiktionary adds what WordNet lacks (forms, register),
and it is already downloaded and pinned by `dictbuild`. CC BY content may be adapted under CC
BY-SA, like the other dictionaries.

**Alternatives considered**: *Wiktionary synonyms alone* (S1: unusable). *Moby Thesaurus* (public
domain, large, but flat lists without senses, word classes or definitions, and many obsolete
words). *Princeton WordNet 3.1* (older; OEWN is its maintained successor). *A separate idiom
dataset* for offline idiom search: none with a clear license was found, and Wiktionary covers
confirmation (R5).

## R2. Storage and catalog

**Decision**: the existing `.ogdict` format (001 R2), format version 1, with additive fields:
`Sense.synonyms` (`[{w, r?, l?}]`), `meta.kind = thesaurus`, and an optional catalog item `kind`
([contracts/catalog.md](contracts/catalog.md)). One entry per WordNet lemma and word class, senses
in WordNet order. `dictbuild` gains an `oewn` source (WN-LMF XML, parsed with `quick-xml`) and a
thesaurus builder; reproducible like the other items. Lookup (001) and spelling (008) skip
thesauri.

**Rationale**: install, update, remove, integrity, attribution and form keys all exist already
(constitution VI: no new format). Older builds ignore the new fields. Estimated size: ~136,000
entries, about 60 MB installed and 12 MB to download; measured in the build task.

**Measured (T021, 2026-12-18)**: 135,965 entries and 169,806 form keys; 61.4 MB installed,
12.1 MB with `zstd -19`; two builds for `--check-reproducible` take 49 s on the development
machine and give the same bytes. All 30 words of the evaluation set have synonyms (each in at
least one word class). `phrase` answers in about 40 ms (debug build).

**Alternatives considered**: a new file type and table schema (more code, a second installer); a
synonym table inside each English dictionary (ties two sources and licenses together, and the
thesaurus would need `wikt-en-en`, 430 MB); WordNet's JSON release (needs a zip reader in
`dictbuild` instead of an XML reader; same effort).

## R3. Forms, senses and ordering

**Decision**: the builder copies `form` keys from Wiktionary for each WordNet lemma of the same
word class, plus WordNet's own irregular forms, also as `form` keys (a `variant` key would make
"brought out" look like a spelling of "bring out" and lose the "Showing results for" note). A query is normalized as in 001;
a `form` hit shows "Showing results for …". Per word class, the first 5 senses with synonyms are
shown, the rest counted in `hidden` (`--all` shows them). Within a sense: unknown/neutral/formal,
informal, dated, offensive; dated and offensive only with `--all`. Register marks as measured in
S1 (all current senses agree), plus WordNet's colloquialism, derogation and archaism marks.

**Rationale**: inflected forms work without `wikt-en-en` installed (FR-008); the strict register
rule never mislabels a word, at the price of many "unknown" (spec assumption).

**Alternatives considered**: a rule-based lemmatizer (WordNet's morphy) at query time (second
mechanism next to form keys; misses irregular forms Wiktionary has); matching Wiktionary senses to
WordNet senses for register (unreliable).

**Refined in US4 (2026-12-19)**: `form` keys are tried also when the headwords found give no
synonyms. WordNet has "improved" and "increasing" as adjectives of their own without synonyms, so
they showed nothing instead of "improve" and "increase". A headword that has synonyms of its own
still wins ("thought" shows the noun, not "think").

## R4. Model requests and answer checks

**Decision**: two requests, each with a worked example and a JSON grammar
([data-model.md §5](data-model.md)), starting from the round 2 prompt
([spike/run2.py](spike/run2.py)) and the round 1 replacement prompt ([spike/run.py](spike/run.py)).
Kinds not asked for are left out of the prompt and the grammar. Core then:

1. drops duplicates, the query itself and results without meaning or example;
2. **phrasal verbs**: keeps the shape "verb + 1–2 particles", allowing a placeholder object
   (something/someone) and trailing words when the verb + particle core is in a dictionary ("turn
   down an offer" stays, confirmed by "turn down"). Otherwise the result is relabelled: idiom when
   the dictionary tags it idiomatic, else phrasing;
3. **sayings**: kept only when confirmed as a whole (R5) — S1 finding 2;
4. **replacements**: kept only when the sentence is unchanged outside the marked span; at most 8;
5. **register**: the dictionary's `informal`/`formal` tag wins over the model's.

**Rationale**: S1 findings 1–3. Relabelling keeps real expressions that only had the wrong kind.
Dropping unconfirmed sayings is stricter than the spec's "mark as not confirmed" for sayings; the
spec is changed accordingly (FR-013), since nearly all unconfirmed ones were invented.

**Alternatives considered**: one request per kind (4× the time for the prompt; S1 shows one request
is fast enough); no sayings from the model at all (would lose the few real ones; the check costs
nothing); an offline proverb search by meaning over Wiktionary glosses (word overlap is too weak
for ideas phrased differently; left for later).

## R5. Confirming expressions

**Decision**: an idiom, phrasal verb or saying is *confirmed* when an installed English–English
dictionary of kind `dictionary` (in practice `wikt-en-en`) has it as a headword, variant or form,
after lowercasing, removing final punctuation, and trying possessives as "one's"/"someone's" and
objects as "someone"/"something". For idioms and phrasal verbs, a shorter run of 2+ words that is a
multi-word or idiomatic entry also confirms ("start from scratch" → "from scratch"). Sayings need
the whole expression. Without such a dictionary, nothing is confirmed and the note says so.

**Refined in US3 (2026-12-18)**, after replaying the 20 recorded spike answers through the checks
against the real `wikt-en-en`: only entries of 2+ words confirm (the one-word entry "swamped" had
confirmed the "idiom" "swamped"), and a saying needs an entry of word class `phrase` (where
Wiktionary puts proverbs; also `proverb`): "Start afresh" (verb), "Busy as a bee" (adjective) and
"Take care of something" had passed as sayings. After the change, of 141 results 127 are kept (53
confirmed, 7 marked not confirmed, the rest phrasings), and the only saying left is "No pain, no
gain".

**Rationale**: S1 finding 5; uses data most users already have for spelling (008).

**Alternatives considered**: putting Wiktionary's idioms into `oewn-en` (duplicates data the user
already has; can be added later if users lack `wikt-en-en`).

## R6. Phrase bank

**Decision**: `core/src/phrase/en/bank.json`, compiled into core, 16 functions (data-model.md §4)
with 6–12 phrases each, written from design inputs §7 and checked by the maintainer before merge.
Matching: exact id or alias; else whole-word match inside a phrase; else, for queries of 5+
characters, an id or alias of 5+ characters that is a longer or shorter form of the query or at
most 1 edit away (2 from 8 characters); a small function in core, no crate.

**Changed in the bank review (T029, 2026-12-22)**: the first rule allowed 2 edits from any id or
alias, so short names matched unrelated words ("least" found `request` through "please"). Over
2,449 words from the project's own texts, words matched only by distance fell from 183 to 51
(from 342 to 95 with the new search words). Some remain ("contract" → `contrast`); the output
names the function it chose.

**Reviewed by the maintainer (T029, 2026-12-22)**: 117 phrases, 90 kept as they were, 27
corrected (one wrong meaning, "the reason is that"; one wrong level, "Could you please …?" is
level 3; two examples too close to the notes, rewritten), and one more found when applying it;
4 descriptions changed, search words added to every function, 23 phrases added (140 in all).
The rules of the notes now apply to the bank: no contractions except in informal phrases, no
"must" or "should", no filler words such as "just" or "really", no exclamation marks. Phrase
bank results now show their meaning in the CLI, like the model's. Eight more functions are
wanted (opening, introducing, next steps, options, recommending, a problem, acknowledging,
absence); they were added after the merge (Follow-ups, 4).

**Rationale**: small, reviewed by hand, works on every device; the notes stay private (FR-023).

**Alternatives considered**: phrases in the thesaurus file (the bank is the maintainer's, not
WordNet's, and changes with the program); generating the bank with the model (not reviewable).

## R7. Backend, API and MCP

**Decision**: offline search is a core function that never goes through the `Backend` (like 008's
rules). `Backend::phrase_model(req) -> PhraseModelResult` runs the model part, with `meta` and
`status` events, implemented by the local backend, the remote client and the server's Ollama
engine. API: `POST /v1/phrase` with `parts` like `/v1/write/check`, and `GET /v1/phrase/functions`;
`Operation::Phrase` (`phrase`) in `info.operations`; a new stream event `phrases` with the offline
groups. MCP tool `find_phrases`. Offline requests on the server run outside the generation queue.

**Rationale**: same shape as 008, which already proved the compatibility tests and the
local-offline/remote-model split (FR-020, FR-021).

**Alternatives considered**: separate paths for synonyms and for model results (two operations
for one feature; clients would need two calls).

## R8. Privacy

**Decision**: queries and sentences live only in memory for the request; the CLI does not call
the history; the server logs method, path, status and time only (as for `/v1/write/check`). A test
searches the data directory and logs for the queries after a run (SC-007).

**Rationale**: FR-016, FR-017; the same guarantee as 008.

## R9. Evaluation

**Decision**: `eval_phrase_v1.json` with 30 words, 20 ideas (the 12 + 8 of S1, the 8 held out) and
10 sentences with a marked word (6 + 4 held out); `offlinegloss eval --only phrase` reports
usable answers, times, dropped and relabelled results by check, confirmed share, and writes a
Markdown rating sheet (meaning right, register right, real) for the maintainer. The rating is
done once before merge; SC-005 and SC-006 are judged on it.

**Rationale**: S1 finding 4: meaning and invented idioms can only be judged by a person; the
automatic figures guard the rest and allow model comparison (007).

**Measured on the real data (T043, 2026-12-19)**: with `oewn-en` installed, 28 of the 30 words have
synonyms (SC-002: at least 27) and 9 of the 10 inflected forms resolve ("increasing": its
base form has no synonyms either). The two without:
- "increase" (verb): WordNet has only the word itself in each sense;
- "obvious" (adjective): WordNet keeps "evident", "apparent" and "plain" in its "similar to"
  synsets, which the builder does not read.

Reading "similar to" for adjectives would be a builder change and a new build of `oewn-en`
(follow-up, not done). The word item "thought" was replaced by "thinks": "thought" is a noun with
synonyms of its own, so it tests no inflected form.

The check on replacements, replayed on the 6 recorded spike answers, keeps 24 of 27. The 3 it
drops all come from "Can you help me understand the report?", where "clarify", "explain" and
"guide" rewrote the rest of the sentence (FR-014).

### E1: `eval --only phrase` with Gemma 4 E2B (T045, 2026-12-19)

Own engine on the development laptop (4 threads, nothing else running), `oewn-en` and
`wikt-en-en` installed. Two runs gave the same answers; the times are of the second.

| | Result | Target |
|---|---|---|
| Words with synonyms | 28/30 | SC-002: ≥ 27 |
| Inflected forms resolved | 9/10 | |
| Usable answers | 30/30 (100 %) | SC-004: ≥ 95 % |
| Time per idea, median / max | 42.1 s / 53.7 s | SC-003: ≤ 40 s |
| Time per sentence, median / max | 11.3 s / 14.8 s | |
| Results shown, ideas / sentences | 122 / 32 | |
| Idioms, phrasal verbs, sayings confirmed | 61/73 (84 %) | |
| Phrasal verbs relabelled | 12 | |
| Dropped: over the limit / repeat or the query / saying no dictionary lists | 2 / 4 / 7 | |

- **SC-003 is missed by a little, and accepted as it is** (maintainer, 2026-12-20). All the time
  is generation: an answer is about 1,300 characters (about 300 tokens) at about 7 tokens/s. The
  spike was faster (17 s) because Ollama generated about 13 tokens/s there and the answers were
  shorter (224 tokens median). Ways to meet it if it matters later: fewer results per kind, a
  shorter `example`, or leaving `meaning` out of phrasings. Replacements, at 11 s, are well
  within it.
- **No replacement was dropped as a changed sentence** in this run: Gemma kept the rest of each
  sentence. But the check cannot see grammar: "Can you assist me understand the report?" and
  "much improved than the old one" pass it. The rating sheet decides SC-006.
- Rating sheet: `target/llm-check/phrase-eval/20261219T064355Z-gemma-4-e2b.md` (not in the
  repository), rated by the maintainer on 2026-12-20; see below.

**The maintainer's rating of the E2B results:**

| | Result | Target |
|---|---|---|
| Ideas: right meaning and register | 114/122 (93 %); 114 of the 115 rated (99 %) | SC-005: ≥ 80 % |
| Ideas: idioms and sayings that are real | 43/44 (98 %); 43 of the 43 rated | SC-005: ≥ 90 % |
| Ideas: phrasal verbs that are real | 25/29; 25 of the 25 rated | |
| Sentences: alternatives that fit | 28/32 (88 %) | SC-006: ≥ 80 % |
| Sentences: words changed outside the marked one | 0 | SC-006: none |

- **SC-005 and SC-006 are met.** All 9 unconfirmed idioms were rated real, so unconfirmed idioms
  stay shown, with their "not confirmed" mark (the plan's risk does not apply).
- **One wrong meaning:** "face up to" was given as "confront the reality of being wrong"; it
  means accepting something unpleasant instead of avoiding it.
- **Ambiguous expressions, left unrated (7):** "lay out", "keep up with", "bring back",
  "knock out", "get through", "learn from" and "take away" have more than one meaning. The
  meaning given is one of them and right for the idea, but a reader may take another. This is a
  quarter of the phrasal verbs. A possible follow-up: mark an expression whose dictionary entry
  lists several senses ("also means …"), from the senses `wikt-en-en` already has.
- **The misfits are grammar, not meaning:** three of the four are in one sentence, where "help"
  takes a bare infinitive ("help me understand") and "aid", "clarify" and "explain" do not; the
  fourth is "felt great interest". A word that fits the meaning can still break the sentence's
  construction, and the checks cannot see it.

**Gemma 4 E4B** (same machine, 4 threads; 8.5 GB of memory, which fits on 16 GB):

| | E2B | E4B |
|---|---|---|
| Words with synonyms / forms resolved | 28/30, 9/10 | 28/30, 9/10 |
| Usable answers | 30/30 | 30/30 |
| Time per idea, median / max | 42.1 s / 53.7 s | 64.4 s / 85.4 s |
| Time per sentence, median / max | 11.3 s / 14.8 s | 17.9 s / 21.0 s |
| Results shown, ideas / sentences | 122 / 32 | 124 / 30 |
| Idioms, phrasal verbs, sayings confirmed | 61/73 (84 %) | 69/78 (88 %) |
| Phrasal verbs relabelled | 12 | 5 |
| Dropped: over the limit / repeat or the query / saying no dictionary lists | 2 / 4 / 7 | 1 / 0 / 4 |

E4B's idioms are confirmed more often and it mislabels fewer phrasal verbs, but it is half again
as slow and misses SC-003 clearly. Its replacements have the same grammar slips ("Can you lend
a hand me understand", "much superior than"). E2B stays the recommended model. Rating sheet:
`target/llm-check/phrase-eval/20261219T070049Z-gemma-4-e4b.md`.

## Follow-ups

Found in the quickstart (T058) and the maintainer's rating (E1); none blocked the merge. All were
done after it (tasks T060–T064); what was decided stands under each.

1. **The hint for a switched-off thesaurus.** With `oewn-en` installed but disabled, `phrase`
   says "No thesaurus installed: offlinegloss dict install oewn-en". It could say that the
   thesaurus is switched off and name `offlinegloss dict enable oewn-en`.
   **Done**: `phrase::search_installed`, used by the CLI and the server; the reason in `skipped` is
   `thesaurus switched off: <ids>`.
2. **The query padded out in the model's results.** For an expression, the model often returns
   the query with words added: for "look into", three of five results were "look into
   something", "look into the details" and "look into the matter". Only exact repeats of the
   query are dropped today. The answer check could also drop a result that contains the whole
   query, or the prompt could ask for expressions without the query's words.
   **Done** in the answer check, so the prompt and its evaluation (E1) stay valid: for a query of
   two or more words, a result that contains the whole query is dropped (`padded`). An idiom that
   the dictionary lists as an entry of its own stays ("give up the ghost" for "give up"), and so do
   sayings. One-word queries are left alone: "work one's fingers to the bone" is a fair answer
   for "work". Inflected forms of the query ("looking into it") are not recognised.
3. **Expressions with more than one meaning.** The maintainer left 7 results unrated because the
   expression has other meanings than the one given ("lay out", "keep up with", "bring back",
   "knock out", "get through", "learn from", "take away"): a quarter of the phrasal verbs. A
   result could say "also means …" when the installed English dictionary (`wikt-en-en`) lists
   further senses; the confirmation check already looks up that entry.
   **Done**: a result has `also`, at most two further meanings from the dictionary. The listed
   meaning with the most words in common with the model's is taken to be the one given and left
   out; obsolete, archaic, dated, historical and rare senses never count, nor do glosses without a
   meaning ("Used other than figuratively …", "Alternative spelling of …"). When no listed meaning
   shares a word with the model's, the first two are shown, and one of them can then be the given
   meaning in other words ("put off": "to delay"), so the output says `also in the dictionary`.
   Checked on the recorded answers of E1 with `wikt-en-en`: 122 results kept.
4. **Eight more phrase bank functions**, wanted since the bank review (R6, T029): `opening`,
   `introducing`, `next-steps`, `options`, `recommending`, `problem`, `acknowledging`, `absence`.
   **Done**: 70 phrases, by the rules of the notes, which a test now checks for the whole bank. No
   example shares more than a common frame ("I would like to introduce") with the notes. The
   search word `introduce` moved from `announcement` to `introducing`. The maintainer has not
   reviewed these phrases yet.
