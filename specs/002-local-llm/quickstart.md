# Quickstart / Validation Guide: 002 Local AI Translation and Word Explanation

Proves the feature end-to-end. Commands and outputs follow [contracts/cli.md](contracts/cli.md);
storage follows [data-model.md](data-model.md); model choices and numbers come from
[research.md](research.md).

## Prerequisites

- Rust stable (≥ 1.85), `cmake` (≥ 3.14) and a C++ compiler, on Linux or macOS (Apple Silicon).
- About 4 GB free disk for the desktop default model, 8 GB+ RAM (16 GB for SC-002 timing).
- A clean data directory: `export OFFLINEGLOSS_DATA_DIR=$(mktemp -d)`
- Dictionaries from feature 001 for the explanation checks:
  `offlinegloss dict install cc-cedict wikt-en-ru wikt-en-en`

## 1. Automated checks (CI gate)

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace                      # ScriptedEngine, snapshots, fixtures; no model, no internet
cargo ndk --platform 26 -t arm64-v8a build -p offlinegloss-llama   # Android build stays green
```
Expected: all green. Covers acceptance scenarios with the scripted engine, including
cancellation timing (SC-003), the memory check at simulated memory levels (SC-006), parser
fallbacks (FR-020) and the "no model" paths (FR-022).

## 2. First-time user path (SC-001: ≤ 3 commands)

```sh
cargo install --path crates/cli                 # `local` feature is on by default
offlinegloss model catalog                      # ★ on gemma-4-e2b-q4km (16 GB desktop)
offlinegloss model install gemma-4-e2b-q4km     # ~3.1 GB, progress, sha256 check; becomes active
offlinegloss translate --to zh "Я читаю книгу в библиотеке."
```
Expected: stderr `ru → zh · gemma-4-e2b-q4km` (plus load progress), stdout streams a Chinese
sentence such as `我正在图书馆看书。`, exit 0.

Resume check (US1-3): start `model install qwen3.5-2b-q4km`, press Ctrl-C at ~30 % (exit 130,
`.part` kept), run it again: progress continues from ~30 %.

## 3. Story 1: translation

| Command | Expected |
|---|---|
| `offlinegloss translate --to en "我每天早上喝一杯咖啡。"` | English sentence; stderr `zh → en` |
| `printf 'Первый абзац.\n\nВторой абзац.' \| offlinegloss translate --to en` | two English paragraphs separated by a blank line |
| `offlinegloss translate --to ru "Привет"; echo $?` | message "source and target are both ru"; exit 2 |
| `offlinegloss translate "   "; echo $?` | usage error; exit 2; no model loaded (no load progress) |
| long story text, Ctrl-C while streaming | output stops within 1 s, `[cancelled]` on stderr, exit 130; `history list` does not show it |
| `offlinegloss --json translate --to zh "Hello" \| jq .from,.to` | `"en"`, `"zh"` |
| `offlinegloss translate -i`, then two lines, wait > `idle_unload_secs` (set to 10 for the test), a third line | third request shows load progress again (reload after idle unload) |

Timing (SC-002, laptop with 16 GB): in interactive mode, the second request shows first words
within 2 s; a one-off `translate` shows first words within 15 s including load.

## 4. Story 2: explanation

```sh
offlinegloss explain книгами --context "Он пришёл домой с книгами." --lang en
```
Expected: dictionary entry for `книга` printed first (immediately), then
`── AI explanation (gemma-4-e2b-q4km) ──` and an explanation with base form `книга`, part of
speech noun, the meaning in this sentence, ≥ 1 sense, exit 0.

| Command | Expected |
|---|---|
| `offlinegloss --json explain 打算 \| jq .explanation.structured,.backed_by_dictionary` | `true`, `true` |
| `offlinegloss explain zzyzx` | `Not in installed dictionaries.`, explanation marked `(not backed by a dictionary)` |
| with no active model (`OFFLINEGLOSS_DATA_DIR` fresh + dictionaries only): `offlinegloss explain книга; echo $?` | dictionary entries, then "AI explanation needs a language model …"; exit 6 |

## 5. Story 3: models and memory

| Step | Expected |
|---|---|
| `offlinegloss model import ~/Downloads/some-model.gguf` | listed with origin `file`, size and memory estimate; file untouched (same mtime/sha256) |
| `head -c 1000000 model.gguf > broken.gguf; offlinegloss model import broken.gguf; echo $?` | rejected ("truncated"); exit 4; nothing added |
| `offlinegloss model list` | `ID NAME SIZE MEMORY ORIGIN STATUS ACTIVE` rows, one active |
| `offlinegloss model use qwen3.5-2b-q4km && offlinegloss translate --to en "你好"` | stderr names `qwen3.5-2b-q4km` |
| simulated low memory: `OFFLINEGLOSS_DEBUG_AVAILABLE_MEM=1000000000 offlinegloss translate --to en "你好"; echo $?` (debug override, `dev-fixtures` builds only) | refused with needed and available memory, suggests a smaller model; exit 7; with `--force-load` it loads |
| Ctrl-C during load progress | loading stops promptly, exit 130 |
| `offlinegloss model remove qwen3.5-2b-q4km --yes; offlinegloss model list` | row gone, file deleted, disk space freed |
| move the active model file away, then `translate` | load fails with a clear message, `model list` shows `broken`; `lookup` still works |

## 6. Story 4: evaluation

```sh
offlinegloss eval --limit 3          # quick: 3 items per direction + 3 words per language
offlinegloss eval                    # full v1 set: ~20 min with Gemma 4 E2B on a 4-core laptop (measured 21 min)
```
Expected: progress on stderr, summary table on stdout (target-language rate, median first
token, median tokens/s per direction; structured rate per language), files
`$OFFLINEGLOSS_DATA_DIR/eval/<timestamp>-<model>.md` and `.jsonl`. The report header names the
model, its version and sha256, `eval set v1`, `prompt version 1`. Ctrl-C mid-run: report written
for the items done, marked incomplete, exit 130. Two reports for different models list the same
items in the same order.

Quality gates for the default desktop model (from the full report): SC-004 target-language rate
≥ 95 % in every direction, plus the reviewer's ratings in the `rating` column (≥ 80 % per
direction); SC-005 structured rate ≥ 90 %.

## 7. Offline check (SC-007, FR-024)

```sh
# Linux: run in a network namespace with no interfaces
unshare -rn sh -c 'offlinegloss translate --to en "Я читаю книгу." && offlinegloss explain книга && offlinegloss eval --limit 1'
```
Expected: all three succeed. (Optional: `strace -f -e trace=connect` shows no `connect` calls.)

## 8. Android (SC-008, build + memory only)

Follow research R3: build with `cargo ndk --platform 26 -t arm64-v8a -t x86_64`, push the CLI
and `qwen3.5-2b-q4km` to an emulator, run `offlinegloss eval --only translate --limit 5`
in `adb shell`. Expected: loads, all items in the target language, peak memory ≤ 2 GB. Speed is
not checked here (feature 005).
