# Quickstart: validating the phrase finder

Contracts: [cli.md](contracts/cli.md), [http-api.md](contracts/http-api.md),
[mcp-tools.md](contracts/mcp-tools.md), [catalog.md](contracts/catalog.md). Needs the `oewn-en`
thesaurus, the `wikt-en-en` dictionary for confirming idioms, and `gemma-4-e2b-q4km` for the model
part.

## 1. Automated checks (CI gate)

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build -p offlinegloss-cli --no-default-features
```

Covers: thesaurus lookups and form resolution on the fixture thesaurus, ordering (offensive last),
phrase bank validation and matching, answer checks on the recorded spike answers, no query in the
data directory or logs (SC-007), the same offline results over CLI, API and MCP, and the 003 and
008 clients (SC-008).

## 2. Data: build and install the thesaurus

```sh
cargo run --release -p dictbuild -- pin oewn
cargo run --release -p dictbuild -- build --only oewn-en --check-reproducible
offlinegloss dict install oewn-en      # from a local catalog, see tools/dictbuild/README.md
offlinegloss dict info oewn-en
```

| Check | Expected |
|---|---|
| build | byte-identical twice; entry count, file size and compressed size recorded in research R2 |
| `dict info` | kind `thesaurus`, license CC BY-SA 4.0, attribution names Open English WordNet, Princeton WordNet and Wiktionary |
| `offlinegloss lookup issue` | no `oewn-en` entry among the hits (thesauri are not dictionaries) |

**Results (2026-12-20, 16 GB laptop, release build; `pin` was done in T021, 2026-12-18):**

- `build --only oewn-en --check-reproducible`: 135,965 entries, the same sha256 twice and the same
  as the T021 build (`ce7b9cc0…`), 1 min 52 s. Published from a scratch folder to a local catalog:
  12.1 MB; `dict install oewn-en` from it installs 135,965 entries.
- `dict info`: kind `thesaurus`, CC BY-SA 4.0, the attribution names Open English WordNet,
  Princeton WordNet and Wiktionary.
- `lookup issue` finds only `wikt-en-en`; with only `oewn-en` installed it says no dictionaries
  are installed.

## 3. Stories 1 and 2: offline

With networking off and no model installed:

```sh
offlinegloss phrase issue
offlinegloss phrase issues
offlinegloss phrase "look into"
offlinegloss phrase --functions
offlinegloss phrase request
offlinegloss phrase however
offlinegloss phrase thanks
offlinegloss phrase idiot --all
```

| Check | Expected |
|---|---|
| `issue` / `issues` | same groups; the second says "Showing results for "issue"" |
| `look into` | the entry of the expression, not of "look" |
| `--functions` | at least the 16 functions of data-model.md §4 with counts |
| `request` | phrases numbered 1–4 from direct to most polite, each with an example |
| `however` | the `contrast` function and the synonyms of "however" |
| `thanks` | the `appreciation` function, with a line naming it |
| offensive or dated synonyms | absent without `--all`, last with it |
| time | under 0.5 s each (SC-001) |
| thesaurus removed | install hint on stderr, bank results still shown, exit 0 |
| `eval --only phrase` word items | at least 27 of 30 words have synonyms (SC-002) |

**Results (2026-12-20):** all rows as expected; `issues` also ran without any network
(`unshare -n`).

- 0.014–0.022 s per command (SC-001); 16 functions; `request` levels 1–4 with examples; `however`
  gives `contrast` and the synonyms; `thanks` shows "Showing results for "thank"" and
  `appreciation`.
- `idiot`: nothing without `--all` (all six synonyms are offensive); with it, all six marked
  `(offensive)`.
- Thesaurus disabled: the install hint, the bank still shown, exit 0. The hint says "No thesaurus
  installed" also when it is installed but disabled.
- Words: 28 of 30 (research R9, E1).

## 4. Stories 3 and 4: with the model

```sh
offlinegloss phrase "start again from the beginning" --ai
offlinegloss phrase "be very busy" --ai --kind idiom
offlinegloss phrase "postpone a meeting" --ai --register formal
offlinegloss phrase address --in "We need to address the billing problem." --ai
offlinegloss phrase help --in "Can you help me understand the report?" --ai
offlinegloss eval --only phrase
```

| Check | Expected |
|---|---|
| ideas | offline results (if any) first, then groups by kind, each with meaning, register, example, marked AI |
| `--kind idiom` | only idioms |
| `--register formal` | no informal result |
| idioms and sayings | each either confirmed or marked "not confirmed" |
| `--in` | at most 8, each sentence differs from the original only in the marked word |
| Ctrl-C while generating | stops at once; offline results stay |
| no model | offline results, then the message that the rest needs a model |
| eval | usable answers ≥ 95 % (SC-004); median time for an idea under 40 s (SC-003); rating sheet filled by the maintainer for SC-005 and SC-006 |

**Results (2026-12-20, Gemma 4 E2B, model loaded for each command):** as expected, with these notes.

- Ideas: 61 s, 28 s (`--kind idiom`) and 57 s, loading included. Only idioms with `--kind idiom`;
  `--register formal` gave two formal results. Unconfirmed idioms ("swamped", "buried under
  work") marked.
- `--in`: four replacements each (19 s), changing only the word. "help" gave "assist", "aid",
  "clarify" and "explain me understand": the grammar slip of the rating (research E1).
- Ctrl-C (SIGINT after 12 s, while loading): `[cancelled]` within 2 s, the synonyms stay.
- No model: the synonyms, then the message, exit 6. It named "AI explanation"; fixed to "Phrase
  search with the model needs a language model" (`registry::choose_phrase`).
- Eval: research R9, E1 (SC-003 missed at 42 s and accepted; SC-004 to SC-006 met).

## 5. Story 5: server and MCP

```sh
offlinegloss serve &
curl -s -X POST 127.0.0.1:7737/v1/phrase -H "Content-Type: application/json" -d '{"query":"issue"}'
curl -s 127.0.0.1:7737/v1/phrase/functions
offlinegloss phrase "be very busy" --ai --server http://127.0.0.1:7737
```

| Check | Expected |
|---|---|
| `/v1/info` | `operations` includes `phrase` |
| offline results | identical to the CLI's with the same data (SC-008) |
| `--server` | offline results from local data, model part from the server |
| MCP host | `find_phrases` listed; `ai: false` answers without loading a model |
| 003 and 008 recorded clients | pass unchanged |

**Results (2026-12-20, `serve --listen 127.0.0.1:7799 --no-auth`):** as expected.

- `/v1/info` lists `phrase`; `POST /v1/phrase {"query":"issue"}` is identical to
  `phrase issue --json` on the same data (SC-008); `/v1/phrase/functions` lists 16.
- `--server` from a data directory with no model: synonyms from local data, the model part from
  the server in 48 s. The server logged `phrase 200 48293ms gemma-4-e2b`, no text.
- `offlinegloss mcp --local` (stdio): `find_phrases` listed; `{"query":"request","register":"formal"}`
  answered in 0.01 s without loading a model, nothing on stderr. Synonyms without a register mark
  stay with `register` (data-model §3).
- For an expression ("look into"), three of the five model results were the query with words
  added ("look into the matter"); only exact repeats are dropped.
- Recorded clients: the full test run (T059).
