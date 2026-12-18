# Quickstart: validating long texts

Contracts: [cli.md](contracts/cli.md), [http-api.md](contracts/http-api.md),
[mcp-tools.md](contracts/mcp-tools.md). Needs `gemma-4-e2b-q4km` for the model part, the
`wikt-en-en` dictionary for spelling, and the long evaluation texts (`eval --only write`). Results
are recorded under each section when the story is done.

## 1. Automated checks (CI gate)

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build -p offlinegloss-cli --no-default-features
```

Covers: dividing, the frame, pair ranking, check selection, coverage and the estimate as pure
functions; the long path with scripted answers (places in the whole text, no duplicate findings,
FR-006 with an unreadable frame); turn-taking on the server with a second client and a client that
leaves; Ollama `num_ctx`, the 400 error and `done_reason: "length"` against a fake Ollama; the
recorded 003 and 008 clients (SC-010).

**Result (2026-12-18)**: fmt and clippy clean; 693 tests pass, 2 ignored (timing tests run on
request: the rules check 30,000 characters in about 20 ms in release mode, SC-007); the build
without `local` works. The recorded 003 and 008 clients pass unchanged (`compat.rs`).

## 2. Story 1: a whole report

```sh
offlinegloss write sections --file report.md
time offlinegloss write check --file report.md --ai --intent report
```

| Check | Expected |
|---|---|
| a report of ~30,000 characters | the plan line with an estimate; findings as they arrive; done in under 35 min (SC-001) |
| estimate | within 40 % of the real time (SC-005; 10 runs over the evaluation texts) |
| next steps only in the last section | not reported missing |
| no next steps anywhere | reported once |
| a 30,001-character text | rule part, then exit 2 naming `--section` |
| Ctrl-C after a few minutes | exit 130; printed findings stay; `not read:` names what is left |
| facts in the first and the last section (SC-009) | both appear in the frame's answer, or an error |

Evaluation (`eval --only write`), long texts shown apart: missing parts found ≥ 80 %, false ≤ 20 %
(SC-002); last third at most 15 points worse than the first (SC-003); repeated sections ≥ 70 %, at
most one false pair per three texts (SC-004); short texts not worse than 008 (SC-006).

**Result (2026-12-18, own engine, Gemma 4 E2B)**: a report of 29,599 characters (64 sections): plan
line "105 requests (18 tone parts, frame, pairs, grammar). About 25 minutes", then one progress line
per request; "AI check: 33 findings · 26 min" (SC-001 met; the laptop suspended in between, wall time
without the suspend 24.5 min). 30,001 characters: exit 2, "the AI check reads at most 30000. Choose
sections to check a longer text". Ctrl-C at request 4 of 45: exit 130 after 1.8 s; the missing parts,
the late main message and a harsh sentence found so far stay printed; "not read: 41 of 45 requests to
the model did not run; check the rest with --section". The next-steps cases and the evaluation
figures are in research.md E1: SC-005 and SC-006 met, SC-002, SC-003 and SC-004 missed (no false
findings; causes and follow-ups recorded there).

## 3. Story 2: only what I need

```sh
offlinegloss write check --file report.md --only spelling,grammar --ai
offlinegloss write check --file report.md --only grammar
offlinegloss write check --file report.md --only spelling,gramar
```

| Check | Expected |
|---|---|
| first command | only spelling and grammar findings; the plan line shows grammar batches only; no intent request; not longer than the grammar part of a full check (SC-007) |
| second (no `--ai`) | no model loaded; one line that grammar needs `--ai`; 30,000 characters in under 2 s (SC-007) |
| third | exit 2, the known names listed |

**Result (2026-12-18)**: `--only grammar` without `--ai` on 29,599 characters: 34 ms, "not run:
grammar (they need the AI check; add --ai)" (SC-007). `--only spelling,gramar`: exit 2 with the known
names. The grammar-only AI run was not timed separately; in the long evaluation texts the grammar
batches are 72–77 % of a full check (research.md E1).

## 4. Story 3: one section

```sh
offlinegloss write check --file report.md --section "Cloud costs" --ai
offlinegloss write check --file report.md --section 3 --section 7 --ai
offlinegloss write check --file report.md --section "Nothing like this"
```

| Check | Expected |
|---|---|
| one section | all findings inside it, with places in the whole file; `not run: missing part, main message` |
| two sections | repeated sections looked for between them only |
| unknown heading | exit 2 and the section list; nothing checked |

**Result (2026-12-18)**: `--section "Cloud costs" --ai`: 3 requests, 32 s (estimate 38 s), the finding
placed in the whole file and named "In section 12 “Cloud costs”", "not run: missing part, main
message (they need the whole text, and sections were chosen)". `--section 12 --section 24`: 4
requests, the two sections found to repeat each other, a grammar finding in each. Unknown heading:
exit 2 with the section list.

## 5. Story 4: the server stays usable

```sh
offlinegloss serve &
offlinegloss write check --file report.md --ai --server http://127.0.0.1:7737 &
offlinegloss translate --to ru "Good morning" --server http://127.0.0.1:7737
```

| Check | Expected |
|---|---|
| translation during the check | starts after at most one check request (SC-008), no `busy` |
| the check | ends with the same findings as without the translation |
| kill the checking client | the server stops the check before its next model request |
| a 010 client against an 008 server, long text | rule part and the "server is older" line |

**Result (2026-12-18, `serve --engine ollama --ollama-model gemma4:e2b`)**: a long check (12,866
characters, 44 requests) through the server; a translation sent at request 3 answered in 2.3 s, no
`busy` (SC-008). The check ended with the same kind of findings as the own engine (nothing missing,
11 grammar changes against 11) in 5 min instead of 10; Ollama judged the tone "fits" where the own
engine called a polite request demanding. Killing the checking client at request 4: the server
logged `write_check 499` in the same second, and a translation right after answered in 2.8 s. A 010
client against an 008 server was not run by hand; the recorded 008 server in
`crates/remote/tests/contract.rs` covers it.

## 6. Story 5: nothing cut silently

With the server's backend set to Ollama (`gemma4:e2b`):

| Check | Expected |
|---|---|
| a long check | each request sends `num_ctx`; same findings as the own engine within model variation |
| a request larger than the context (test hook) | error "too long for the model's context", never a shortened answer |
| translation of a long text | chunks fit; no request over the context |

**Result (2026-12-18)**: `ollama ps` showed `gemma4:e2b` at context 4096 during the check (`num_ctx`
sent; SC-009). Oversized requests and cut answers are covered by `crates/server/tests/ollama.rs`
(`nothing_is_cut_without_an_error`); a long translation through Ollama was not run by hand.
