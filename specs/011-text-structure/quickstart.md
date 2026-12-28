# Quickstart: validating text structure

Contracts: [cli.md](contracts/cli.md), [http-api.md](contracts/http-api.md),
[mcp-tools.md](contracts/mcp-tools.md). Only section 2 needs a model (`gemma-4-e2b-q4km`). Results
are recorded under each section when the story is done.

## 1. Automated checks (CI gate)

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build -p offlinegloss-cli --no-default-features
```

Covers: English sentences as before; formats; the made-up language (SC-011); repair of damaged texts
against their originals (SC-003 to SC-005) and no lost word (FR-010); breaks (SC-006); recognition
(SC-012); Markdown and Org alike (SC-013); recorded clients (SC-010); speed (SC-008, on request).

## 2. Story 1: a long text without headings

```sh
offlinegloss text structure --file report.md
offlinegloss write check --file report.md --paragraph 3-5
offlinegloss eval --only write
```

| Check | Expected |
|---|---|
| structure of a text without headings | every paragraph with number, length, first words |
| `--paragraph 3-5` | findings only there; the quoted places fit the whole text |
| the same report as `.org` | same paragraphs and findings; nothing from tables, source blocks, properties |
| evaluation with and without headings | SC-001, SC-002 |

**Result, 2026-12-27**: all four as expected; figures in [research.md E1](research.md).

## 3. Story 2: raw OCR text

```sh
offlinegloss text repair --file scan.txt --out clean.txt
offlinegloss text repair --file scan.txt --list
```

| Check | Expected |
|---|---|
| summary | counts per kind, doubtful changes and lines named |
| `scan.txt` | unchanged |
| repairing `clean.txt` | `This text needs no repair.` |
| the maintainer's OCR book (local only) | at most 5 % of the paragraphs start in the middle of a sentence (SC-007) |

**Result, 2026-12-27**: as expected; the book has 5.2 %, or 4.9 % without the command line at the top of
the file. Figures in [research.md E2](research.md).

## 4. Story 3: one solid block

```sh
offlinegloss text breaks --file note.txt
offlinegloss text breaks --file note.txt --review
```

| Check | Expected |
|---|---|
| each proposal | a sentence start and the words before and after |
| accept one, skip one, save | one blank line more, nothing else changed (`diff`) |

**Result, 2026-12-27**: as expected. Figures in [research.md E3](research.md).

## 5. Story 4: an overlong paragraph

```sh
offlinegloss write check --file ru.txt
offlinegloss write review --file ru.txt
```

| Check | Expected |
|---|---|
| a Russian and a Chinese text with a paragraph over the limit | one finding with a place to break; the line that style, spelling and grammar were not checked |
| an English paragraph of 8 short sentences | a finding with `--profile email`, none with `--profile document` |
| the same with short paragraphs | no finding; the line is still there |
| `--ai` with a Russian text | declined, naming what can be done |
| a Spanish text | not supported; the message names the three languages |

Result 2026-12-27: all as expected, with texts of this project in English, Russian and Chinese.

## 6. API and MCP

`docs/api.md` examples run as tests. By hand: `text_structure`, `repair_text` and `suggest_breaks`
from an MCP client.

Result 2026-12-27: all as expected, also over HTTP with 100,000 characters in each language.

## 7. The whole guide again (T072)

Result 2026-12-28: format, lint, 916 tests and the build without `local` (47 tests) pass. Sections 2 to
5 by hand: as expected, after two corrections (columns side by side, an email of one paragraph; see
[research.md E6](research.md)). Speed test on request:
`cargo test --release -p offlinegloss-core --test structure_speed -- --ignored --nocapture`.
