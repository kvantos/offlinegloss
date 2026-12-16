# Quickstart: validating the writing assistant

Contracts: [cli.md](contracts/cli.md), [http-api.md](contracts/http-api.md),
[mcp-tools.md](contracts/mcp-tools.md). Needs the `wikt-en-en` dictionary for spelling, and
`gemma-4-e2b-q4km` for the model part.

## 1. Automated checks (CI gate)

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build -p offlinegloss-cli --no-default-features
```

Covers: every rule with fixtures, expected rule findings of the evaluation set (SC-002), checks of
recorded model answers, file safety and stored data (SC-007), the same findings over CLI, API and
MCP, and the 003 client (SC-008).

## 2. Story 1: instant check, offline

With networking off and no model installed:

```sh
offlinegloss write check "We will utilize the new tool in order to make reports."
offlinegloss write check --file mail.txt
offlinegloss write check --file mail.txt --profile document
```

| Check | Expected |
|---|---|
| first command | `utilize → use`, `in order to → to`, each with a reason; exit 0 |
| email without greeting and closing | both reported |
| 24-word sentence | long as email, not as document |
| 1,000-word file | under 1 second (SC-001) |

**Results (2026-12-16, 16 GB laptop, release build, `wikt-en-en` 2026.12.07):**

- All four rows as expected; the first command also ran without any network (`unshare -n`).
- 1,051 words: 0.60 s on the first run, 0.12–0.13 s after that (SC-001: under 1 s).
- Evaluation set, 42 texts: 56 of 56 expected rule findings, 1 of 57 reported ones wrong (SC-002).
  The first run had 54 of 56 and 7 of 61 wrong; rules were then corrected on the same texts, so this
  is not an independent measurement. Real use (SC-009) decides.
- Spelling: no finding in the 42 correct texts; 20 of 20 common misspellings found (all 20 were also
  used to choose the built-in list).
- README and `docs/`: used to find false findings; technical words such as `systemd` stay unknown
  until own words arrive with story 4.

## 3. Story 2: does the text do its job?

Use the texts `r1` (no date) and `r2` (complete) of [spike-cases.json](spike-cases.json).

```sh
offlinegloss write check --file r1.txt --ai --intent request --audience manager
offlinegloss write check --file r2.txt --ai --intent request --audience manager
offlinegloss write check --file r1.txt --ai
```

| Check | Expected |
|---|---|
| `r1` | rule findings first, then "by when" missing with advice |
| `r2` | nothing missing, tone fits |
| no `--intent` | `request (proposed; …)` |
| Ctrl-C during the AI check | stops at once, exit 130, rule findings stay |
| no model installed | rule findings, then the message, exit 6 |
| 202-word email `L1` | record the time; target 70 s (SC-004). 2026-12-16: 67 s, with `--intent` 60 s |

## 4. Stories 3 and 4: wordings and review

```sh
offlinegloss write wordings "Could you please review the contract?" --quote "Could you please review the contract?" --problem "no date"
offlinegloss write review --file mail.txt --out mail-new.txt
```

The wording has a placeholder and no invented date. In the review, take one of each decision and stop
before saving: `mail.txt` is unchanged. Repeat and save. Check `mail-new.txt` again: the dismissed
finding is hidden and counted; `--show-hidden` shows it. Search the data directory for a sentence of
the mail: no match.

## 5. Story 5: settings

```sh
offlinegloss config set write.email.sentence_words 25
offlinegloss config set write.off filler
offlinegloss config set write.email.sentence_words ""
```

## 6. Story 6: server and MCP

Run `offlinegloss serve`, then the curl examples of `docs/api.md`. Set `remote.url` and repeat
section 3; stop the server and repeat: rule findings, then the message. In an MCP host, ask it to check
a text with `check_text`.

## 7. Quality

```sh
offlinegloss eval --only write --model gemma-4-e2b-q4km
offlinegloss eval --only write --model qwen3.5-4b-q4km
offlinegloss eval compare <report> <report>
```

Compare the held-out figures with SC-003 to SC-005 and [research.md](research.md) S1. The maintainer
rates the wordings (SC-006).
