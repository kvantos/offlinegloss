# OfflineGloss

Privacy-first offline dictionary and translator for **Chinese, English and Russian**.

- **Offline**: dictionaries and language models are downloaded once and every lookup,
  translation and explanation runs on your device. Nothing you look up, translate or explain is
  sent anywhere; the only network access is the catalogs and downloads you start yourself,
  and your own home server if you set one up.
- **Local AI translation** between the three languages, streamed as it is written, and
  **word explanations** in context (base form, senses, examples), checked against your
  installed dictionaries. Runs on the CPU (Metal on Apple Silicon) with a small open model.
- **Smart lookup**: inflected Russian forms (`книгами` → `книга`), stress marks and ё/е ignored,
  Chinese by simplified or traditional characters or by pinyin with or without tones
  (`tushuguan`, `tu2 shu1 guan3`), prefix suggestions when nothing matches.
- **Your own dictionaries**: import StarDict files (`.ifo` + `.idx` + `.dict`/`.dict.dz`).
- **History and favorites** stored locally; history can be turned off.
- **Writing check** for your own English texts: long sentences, simpler words, spelling, missing
  parts and tone, each with the reason. It suggests; you decide.
- **Paragraphs and raw text** in all three languages, without a model: repair text from a scan
  (broken lines, split words, page numbers) and see where a new paragraph could start.
- **Phrase finder**: other ways to say a word or an idea. Synonyms by sense and polite phrases
  for asking, thanking or refusing work offline; with the local model also phrasings, idioms,
  phrasal verbs and sayings, each with its meaning, register and an example.
- **Home server**: one machine with enough memory translates for your other devices, offers an
  [HTTP API](docs/api.md) to your scripts and apps, and gives AI assistants (Claude Code,
  GitHub Copilot) the dictionaries, translation and writing check as MCP tools. Ollama can be its engine.

Status: dictionary lookup (001), local AI translation and explanations (002), home server, HTTP API
and MCP (003), the choice of models (007), the writing check (008, 010), the phrase finder (009) and
text structure (011) are implemented, on the command line. The desktop GUI and the Android app follow — see [docs/roadmap.md](docs/roadmap.md).

## Quick start

Requires [Rust](https://rustup.rs) 1.88 or newer, [CMake](https://cmake.org) and a C++
compiler (Linux or macOS; they build llama.cpp). No system SQLite or OpenSSL.

```sh
cargo install --git https://github.com/kvantos/offlinegloss offlinegloss-cli
offlinegloss dict install cc-cedict
offlinegloss lookup 图书馆
```

```
── CC-CEDICT Chinese–English ─────────────────
图书馆 (圖書館)  tú shū guǎn
  1. library
```

For translation, install a language model (3.1 GB download, needs about 5 GB of free
memory; `qwen3.5-2b-q4km` is smaller):

```sh
offlinegloss model install gemma-4-e2b-q4km
offlinegloss translate "Я читаю книгу в библиотеке." --to zh
offlinegloss explain книгами --context "Он пришёл домой с книгами."
```

Bigger machines can use bigger models: `offlinegloss model catalog` marks the models that fit
yours and shows how fast each runs. You can also add MADLAD-400 3B, a translation-only model,
and send Chinese to Qwen3.5 4B ("Strong for Chinese."):

```sh
offlinegloss model install madlad400-3b-q4km        # becomes the translation model
offlinegloss model install qwen3.5-4b-q4km
offlinegloss model use qwen3.5-4b-q4km --lang zh    # Chinese texts and words go to Qwen
```

Explanations always use a general model (Gemma or Qwen).

More dictionaries: `offlinegloss dict catalog`, then `offlinegloss dict install wikt-en-ru`
(Russian→English with inflected forms), `wikt-en-zh`, `wikt-en-en`, … See the full
[command reference](docs/cli.md).

## Everyday use

```sh
offlinegloss lookup книгами            # → книга (instrumental plural)
offlinegloss lookup tushuguan          # pinyin without tones
offlinegloss suggest кни               # headwords starting with a prefix
offlinegloss dict import ~/dicts/My/My.ifo
offlinegloss translate -i               # interactive translation, model stays loaded
offlinegloss model catalog              # models, memory, speed on this machine
offlinegloss history list               # lookups, translations and explanations
offlinegloss fav add книга
offlinegloss config set history.enabled false
```

Add `--json` to any command for scripting (stable output, see [docs/cli.md](docs/cli.md)).

### Check your own English text

```sh
offlinegloss write check --file mail.txt
offlinegloss write review --file mail.txt   # decide on each finding, then save
```

Marks long sentences, passive voice, simpler words, spelling, a missing greeting or closing, each with
the reason. It works offline without a model and never changes your text. With `--ai`, your local model
also looks for missing parts (a request without a date), a late main message, tone, grammar and
sections of a report that repeat each other; `offlinegloss write wordings` asks it for other wordings of
one sentence. A small model misses things and is sometimes wrong, so read its findings as questions
([details](docs/cli.md#checking-your-own-english-text)). Reports of up to 30,000 characters are
read part by part, which takes minutes; `--only spelling,grammar` or `--section 3` (see
`write sections`) make it shorter.

### Repair raw text and find paragraphs

```sh
offlinegloss text repair --file scan.txt --out clean.txt   # joins lines and split words
offlinegloss text breaks --file clean.txt --review         # decide on each new paragraph
offlinegloss text structure --file clean.txt               # numbered paragraphs
offlinegloss write check --file clean.txt --paragraph 3-5  # check only these
```

For English, Russian and Chinese; plain text, Markdown and Org files. No word is changed, and every
change has a reason ([details](docs/cli.md#paragraphs-and-raw-text)).

### Find another way to say it

```sh
offlinegloss dict install oewn-en             # the thesaurus, 12 MB
offlinegloss phrase issue                     # synonyms by sense
offlinegloss phrase request                   # from "Please …" to "I would be grateful if …"
offlinegloss phrase "be very busy" --ai       # phrasings, idioms, phrasal verbs, sayings
offlinegloss phrase address --in "We need to address the billing problem." --ai
```

Model results take about 40 seconds and can be wrong: each has its meaning, and an idiom no
installed dictionary lists is marked "not confirmed" ([details](docs/cli.md#finding-other-ways-to-say-something)).

## Home server and AI assistants

Run the model on one machine and use it from the others:

```sh
offlinegloss serve --listen 0.0.0.0:7737          # on the machine with the model
offlinegloss server token                          # the token clients need

offlinegloss config set remote.url http://192.168.1.20:7737   # on each client
offlinegloss config set remote.token <TOKEN>
offlinegloss translate "Я читаю книгу." --to zh   # runs on the server
```

Lookups stay local on each client. Let an AI assistant use OfflineGloss as MCP tools
(`lookup`, `suggest`, `translate`, `explain`, `check_text`, `list_sections`, `suggest_wordings`,
`find_phrases`, `info`):

```sh
claude mcp add offlinegloss -- offlinegloss mcp
```

Remote access through Tailscale or Caddy, the token, a systemd service, GitHub Copilot setup
and Ollama: [docs/server.md](docs/server.md). The HTTP API with examples:
[docs/api.md](docs/api.md).

## Building from source

```sh
git clone https://github.com/kvantos/offlinegloss && cd offlinegloss
cargo build --release            # binary: target/release/offlinegloss (needs cmake + C++)
cargo test --workspace           # no internet and no real model needed
```

Local AI is the `local` feature, on by default. Without CMake you can still build the
dictionary-only program with `cargo build --release --no-default-features`; then
`translate`, `explain` and `eval` exit with code 6.

Workspace: `crates/core` (dictionaries, lookup, prompts and parsing, user data — no network,
UI or llama.cpp code), `crates/llama` (local inference via llama.cpp),
`crates/remote` (downloads and the server client), `crates/server` (home server: HTTP API,
MCP tools, Ollama engine), `crates/cli` (the `offlinegloss` command),
`tools/dictbuild` (builds the curated dictionary catalog; see its
[README](tools/dictbuild/README.md)). Design documents live in [specs/](specs/) and
[docs/architecture.md](docs/architecture.md).

## Data, privacy and storage

Everything is stored in one data directory (override with `--data-dir` or
`OFFLINEGLOSS_DATA_DIR`): the dictionaries, the downloaded models (`models/`), and `user.db`
with your dictionary and model lists, history and favorites, your own words for the spelling check, and
keyed hashes of the writing findings you dismissed. The texts you check and the phrases you
search for are never stored. Default location: `~/.local/share/offlinegloss` on Linux,
`~/Library/Application Support/offlinegloss` on macOS. Settings are in
`config.toml` in the platform config directory (`OFFLINEGLOSS_CONFIG` to override).
No telemetry; the download client sends no user or device information beyond a generic
`offlinegloss/<version>` user agent. `translate`, `explain`, `write` and `eval` never open a network
connection unless you set a home server (`remote.url`): then translations, explanations and the AI
parts of the writing check and the phrase finder go to that server only, and it keeps no history and logs no text. Otherwise the text you give
them stays on your device (the test suite checks both).

Installed size of the catalog dictionaries (December 2026 sources; download in brackets):
CC-CEDICT 37 MB (10 MB), `wikt-en-ru` 133 MB (21 MB), `wikt-en-zh` 73 MB (18 MB),
`wikt-en-en` 431 MB (104 MB), `oewn-en` 61 MB (12 MB), `wikt-ru-ru` 663 MB (89 MB), the other ru/zh-Wiktionary
directions 1–29 MB each.

## Dictionary data and licenses

The code is MIT-licensed ([LICENSE](LICENSE)). The curated dictionaries are separate works
under their own licenses, hosted as release assets and never bundled with the program:

| Dictionary | Source | License |
|---|---|---|
| `cc-cedict` | [CC-CEDICT](https://cc-cedict.org/wiki/), © MDBG and CC-CEDICT contributors | CC BY-SA 4.0 |
| `wikt-en-*`, `wikt-ru-*`, `wikt-zh-*` | [Wiktionary](https://www.wiktionary.org/) contributors, extracted with [wiktextract](https://github.com/tatuylonen/wiktextract) ([kaikki.org](https://kaikki.org)) | CC BY-SA 4.0 (and GFDL) |
| `oewn-en` (thesaurus) | [Open English WordNet](https://en-word.net/) (CC BY 4.0), based on [Princeton WordNet](https://wordnet.princeton.edu/) (WordNet License); inflected forms and register marks from Wiktionary contributors | CC BY-SA 4.0 |

`offlinegloss dict info <id>` shows the license, attribution and source of each installed
dictionary. Imported StarDict dictionaries keep whatever license they came with. The phrase
bank's phrases were written for OfflineGloss and are MIT like the code.

**Known gap**: direct Chinese↔Russian coverage is limited to what the Russian and Chinese
Wiktionaries contain, which is small. Large zh↔ru dictionaries (e.g. BKRS) have no clear
redistribution license, so they are not in the catalog; if you own a StarDict copy, import it.

## Language models and licenses

The models are separate works, downloaded from Hugging Face at pinned versions and checked by
SHA-256; they are never bundled with the program. `offlinegloss model info <id>` shows the
license and attribution.

| Model | Source | License |
|---|---|---|
| `gemma-4-e2b-q4km` (desktop default) | [Gemma 4 E2B](https://huggingface.co/google/gemma-4-E2B), Google DeepMind; GGUF by [Unsloth](https://huggingface.co/unsloth) | Apache-2.0 |
| `gemma-4-e4b-q4km` (16 GB machines) | [Gemma 4 E4B](https://huggingface.co/google/gemma-4-E4B), Google DeepMind; GGUF by Unsloth | Apache-2.0 |
| `qwen3.5-4b-q4km`, `qwen3.5-2b-q4km` (phone default) | [Qwen3.5](https://huggingface.co/Qwen), Qwen Team, Alibaba Cloud; GGUF by Unsloth | Apache-2.0 |
| `madlad400-3b-q4km` (translation only) | [MADLAD-400 3B](https://huggingface.co/google/madlad400-3b-mt), Google; GGUF by [mtsdurica](https://huggingface.co/mtsdurica/madlad400-3b-mt-Q4_K_M-GGUF) | Apache-2.0 |

Inference uses [llama.cpp](https://github.com/ggml-org/llama.cpp) (MIT) through the
`llama-cpp-2` crate. You can also import your own GGUF file with `offlinegloss model import`.
Small models make mistakes: check important translations, and note that `explain` always
shows the dictionary entries before the AI explanation.
