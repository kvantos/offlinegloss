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
