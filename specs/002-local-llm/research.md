# Research: Local AI Translation and Word Explanation (002)

Each item: **Decision / Rationale / Alternatives considered**. Measurements come from a throwaway
spike program outside the workspace, run on 2026-12-07; it was removed at the end of feature
002 (commit 82581cc and earlier still contain it as `spikes/llm/`). Raw results were kept
locally in `target/spike/` (not committed).

**Spike machine (desktop)**: Intel i7-8559U (4 cores / 8 threads, AVX2, 2018 laptop), 16 GB RAM,
no usable GPU, Linux; 4 threads, context 4096, CPU only. This is at the slow end of the "typical
laptop" assumed by SC-002, so the numbers are a floor.

**Spike machine (phone)**: Android emulator, API 36.1 `google_apis_playstore` x86_64 image with
the built-in ARM translation, 4 cores. See R3 for why it ran with 3.5 GB instead of 6–8 GB.

## Go / no-go

**GO** for local inference with llama.cpp on Linux and Android (x86_64 and arm64 builds; both
run in the emulator, see R3), and **GO for macOS correctness**: a one-off `macos-spike` job of
`.github/workflows/llm-smoke.yml` (run 48016731405, 2026-12-08; the job is now replaced by the
real-model smoke job) built the spike with Metal on a
GitHub `macos-latest` runner and ran the quick set with Qwen3.5 0.8B (see R1). **macOS speed is
not yet measured**: the hosted runner is a virtual machine ("Apple M1 (Virtual)") whose GPU is
emulated, and generation ran at about 0.1 tokens/s, which says nothing about a real Mac. SC-002
on macOS stays open until a manual run on real Apple Silicon hardware measures it (the smoke
job runs on the same kind of VM, so it checks correctness only).

## R1. Inference runtime and build

**Decision**: `llama-cpp-2 = "=0.1.161"` (llama.cpp bindings, pinned exactly) with
`default-features = false, features = ["common"]`; on Android add `android-static-stdcxx`, on
macOS add `metal`. No OpenMP (ggml's own thread pool). It lives in a new crate
`crates/llama` (`offlinegloss-llama`), behind the CLI cargo feature `local` (default on).
Building requires `cmake` and a C++ compiler; a clean build of llama.cpp takes 3.5 min on the
spike machine (then cached).

**Measured**:
- Linux x86_64: builds and runs first try; no `unsafe` code was needed in the spike, so the
  workspace's `unsafe_code = "forbid"` lint stays.
- Android: `cargo ndk --platform 26 -t arm64-v8a -t x86_64 build --release` with NDK 30: both
  build first try (2 min each), 8.5 MB static binaries.
- macOS (GitHub `macos-latest` runner: Apple M1 (Virtual), 3 cores, 7.5 GB, Metal through the
  VM's emulated GPU; Qwen3.5 0.8B, context 4096): builds with the `metal` feature first try;
  load 1.8 s; load cancellation works; 4/4 translations in the target language with the same
  meaning as on Linux (e.g. `我在图书馆阅读一本书。`); generation cancellation immediate; the
  explanation is valid JSON; peak memory footprint 0.9 GB (max RSS 1.45 GB). Speed is not
  representative: first token 8–9 s and about 0.1 tokens/s on the emulated GPU.
- Load cancellation: the load progress callback returning `false` aborts loading (measured:
  the abort took effect for every model; memory is freed when the error is dropped).
- Generation cancellation: polling the cancel flag once per generated token stopped output in
  < 0.001 ms after the flag was set, i.e. at most one token's time later (≤ 200 ms at 5 tokens/s).

**Rationale**: constitution mandates llama.cpp via `llama-cpp-2`; the exact pin avoids
surprise breakage from a fast-moving binding (70+ releases); OpenMP off avoids shipping
`libgomp`/`libomp` on Android and macOS.

**Alternatives considered**: `llama_cpp` crate (less maintained); calling `llama-server` as a
subprocess (second process to manage, no fit for Android); `candle` (pure Rust, but no
quantized Gemma 4 / Qwen3.5 support of the same quality and speed on CPU).

## R2. Default models

All candidates are 4-bit `Q4_K_M` GGUF builds by Unsloth (quantizations of the original
Apache-2.0 models). Desktop numbers: 12 translations (6 directions × 2 sentences), 3 word
explanations, medians.

| Model | File | Peak RAM | Load | First token | Tokens/s | Translations in target language | Explanation JSON valid | Explanation time |
|---|---|---|---|---|---|---|---|---|
| Qwen3.5 0.8B | 0.50 GB | 1.0 GB | 0.5 s | 0.38 s | 21.9 | 12/12 | 3/3 | 17–21 s |
| Qwen3.5 2B | 1.22 GB | 2.0 GB | 0.8 s | 0.84 s | 11.6 | 12/12 | 3/3 | 24–27 s |
| Qwen3.5 4B | 2.61 GB | 4.3 GB | 1.3 s | 2.04 s | 6.0 | 12/12 | 3/3 | 48–58 s |
| Gemma 4 E2B | 2.95 GB | 4.3 GB | 1.5 s | 1.02 s | 10.6 | 12/12 | 3/3 | 17–29 s |
| Gemma 4 E4B | 4.73 GB | 5.7 GB | 3.3 s | 1.99 s | 5.7 | 12/12 | 3/3 | 40–49 s |

Quality, read by hand:
- **Gemma 4 E2B**: all 12 translations correct and idiomatic (e.g. "She has been learning
  Chinese" → "Она учит китайский уже три года"); explanations: right base form `книга` for
  `книгами`, clean senses, correct pinyin `dǎsuàn` and IPA.
- **Gemma 4 E4B**: translations as good as E2B; explanations gave the inflected form `книгами`
  as base form; twice as slow as E2B.
- **Qwen3.5 4B**: translations good; explanations right base form but put JSON fragments inside
  the sense strings (`"{\"definition\": …"`), and are the slowest.
- **Qwen3.5 2B**: translations understandable with visible mistakes ("library" →
  "Книжная лавка"/"Книжная полка" (bookshop/bookshelf), lost the "has been" tense); explanations used the inflected form as base form and
  filled senses with example sentences.
- **Qwen3.5 0.8B**: wrong meanings in Russian output ("Её изучали китайский", "Это вопрос,
  который я не ожидал"), explanations with garbage senses (`", {"`). Not usable.

**Decision**:
- **Desktop default: Gemma 4 E2B** (`gemma-4-e2b-q4km`). Best quality of the small models and
  meets SC-002 on the slow spike laptop: first token 1.0 s (< 2 s), load + first token 2.5 s
  (< 15 s).
- **Desktop alternative: Qwen3.5 4B** (`qwen3.5-4b-q4km`): a second model family for
  comparison and for users who prefer it for Chinese; first token is 2.0 s here, so it is not the
  default.
- **Phone default: Qwen3.5 2B** (`qwen3.5-2b-q4km`): the only candidate with acceptable quality
  that fits a 6 GB phone (R3). Also recommended on desktops with less than ~8.5 GB RAM, where
  Gemma 4 E2B is not recommended (FR-003 rule in data-model §1). Its translation mistakes are
  a known limitation; the phone default is revisited on a real phone in feature 005 (Gemma 4 E2B
  on 8 GB phones is the first thing to try there).
- Not in the catalog: Qwen3.5 0.8B (quality), Gemma 4 E4B (slower than E2B without better
  results on this test; users can import it).

**Full evaluation (T079, 2026-12-08)**: `offlinegloss eval` with eval set v1 (180 translations,
30 per direction; 30 words) on the spike laptop, 4 threads, context 4096. Installed
dictionaries: CC-CEDICT and `wikt-en-ru` (no English monolingual dictionary, so English words
have no dictionary check). Reports: `<data>/eval/20261208T172838Z-gemma-4-e2b-q4km.md`,
`20261208T180851Z-qwen3.5-2b-q4km.md`, `20261208T182617Z-qwen3.5-4b-q4km.md` (kept locally).

| Model | Target language, worst direction (SC-004 ≥ 95 %) | Structured (SC-005 ≥ 90 %) | Matches dictionary | First token (median) | Tokens/s | Explanation (median) | Whole run |
|---|---|---|---|---|---|---|---|
| Gemma 4 E2B | 30/30 in all 6 directions | 30/30 | 18/18 | 1.4–1.6 s | 10.3–11.1 | 24–27 s | 21 min |
| Qwen3.5 2B | 29/30 (97 %): zh→ru, en→ru | 30/30 | 18/18 | 1.1 s | 11.9–12.8 | 20–24 s | 17 min |
| Qwen3.5 4B | 29/30 (97 %): en→ru | 30/30 | 17/18 | 2.7–2.8 s | 5.7–6.2 | 46–52 s | 40 min |

Checked by hand:
- Not in the target language: Qwen3.5 2B switched to Chinese halfway through a zh→ru sentence
  ("…искусственный интеллект将对教育行业带来深刻变革。") and left "helpful" in English in
  en→ru; Qwen3.5 4B left the same "helpful". Gemma 4 E2B had no such item.
- `matches_dictionary = false`: one item, Qwen3.5 4B on `книгами`: base form `книга` is right
  and "a written work on paper or electronic media" is the dictionary's "book" in other words,
  so it does not contradict the first sense; its third sense "a case or container
  (colloquial)" is wrong. Gemma 4 E2B and Qwen3.5 2B gave "book".
- With the dictionary reference in the prompt and the dictionary headword overriding the
  model's base form (R8), Qwen3.5 2B's explanations no longer show the spike's inflected base
  forms or example sentences as senses; its senses are sometimes redundant ("books; books
  (plural)"). Qwen3.5 4B's JSON fragments in senses are gone (grammar-constrained output).

**Defaults confirmed**: all three meet SC-004 and SC-005; Gemma 4 E2B is the only one with no
miss and stays the desktop default; Qwen3.5 2B stays the phone default (lowest memory, fastest,
both gates met). The catalog `default` flags are unchanged. The reviewer's `rating` column
(SC-004's ≥ 80 % per direction) is still open (T080).

**Rationale**: SC-002 (speed) and SC-004/SC-005 (quality) on desktop; memory limits on phone.
The 12-sentence spike set is small: the 180-item evaluation set (R9) re-checks the defaults
before the catalog is published.

**Alternatives considered**:
- *PLaMo 3 Translate 0.8B* (translation-specialized, zh/ru supported): PLaMo Community License
  requires "Built with PLaMo" attribution and treats models trained on its output as derived
  models; it cannot explain words. Rejected (license, single-purpose).
- *Tencent Hy-MT 1.8B/MT2* (translation-specialized): custom license ("other"), Russian
  support not confirmed by a primary source, translation only. Rejected.
- *Larger models (7–9B)*: better quality but 5–6 GB at 4 bit and ≤ 4 tokens/s on the spike
  machine; users can import them on desktop.

**Sources**: model cards [unsloth/gemma-4-E2B-it-GGUF](https://huggingface.co/unsloth/gemma-4-E2B-it-GGUF),
[google/gemma-4-E2B](https://huggingface.co/google/gemma-4-E2B) (Apache-2.0),
[unsloth/Qwen3.5-2B-GGUF](https://huggingface.co/unsloth/Qwen3.5-2B-GGUF),
[unsloth/Qwen3.5-4B-GGUF](https://huggingface.co/unsloth/Qwen3.5-4B-GGUF),
[Qwen/Qwen3.5-2B](https://huggingface.co/Qwen/Qwen3.5-2B) (Apache-2.0),
[pfnet/plamo-3-translate-0.8b-GGUF](https://huggingface.co/pfnet/plamo-3-translate-0.8b-GGUF),
[tencent/Hy-MT2-1.8B-GGUF](https://huggingface.co/tencent/Hy-MT2-1.8B-GGUF).

## R3. Android feasibility (emulator)

**Decision**: GO for Android (phone default Qwen3.5 2B, context 2048). Phone speed is not
measured here (emulator speed is not representative), and is measured on a real phone in
feature 005 (spec clarification).

**Measured** (emulator, x86_64 build, Qwen3.5 2B, context 2048, 4 threads):
- loads in 1.1 s; **peak memory 1.4 GB** for the whole program (desktop at context 4096: 2.0 GB);
- 12/12 translations in the target language, same text as the desktop run; 3/3 valid JSON
  explanations; cancellation immediate;
- speed 1.0 token/s, first token 9–19 s: about 12× slower than the same CPU outside the
  emulator, so not representative.

**arm64 build** (`arm64-v8a` binary run through the emulator's ARM translation, Qwen3.5 0.8B,
quick set): starts, loads (0.7 GB after load), and produced 4/4 translations in the target
language, word for word the same as on desktop; load cancellation and generation cancellation
work. It was stopped during the explanation step, which is too slow under ARM translation to
be useful; explanation code is not architecture-specific. Real arm64 hardware is feature 005.

**Deviation from FR-030 / SC-008 ("6–8 GB emulator")**: a first run with an 8 GB emulator was
killed by the host's out-of-memory killer (the 16 GB laptop also runs the desktop session), so
the emulator ran with **3.5 GB** (2.5 GB available to apps after boot). That is stricter than
a 6–8 GB phone, which typically leaves 2.5–4 GB to the foreground app, so the memory result
carries over; Gemma 4 E2B (4.3 GB peak) could not be tried. The emulator ran in a separate,
memory-capped systemd scope so that a second out-of-memory kill could only stop the emulator.

**Quickstart §8 with the finished CLI (T081, 2026-12-08)**: x86_64 Android build of
`offlinegloss-cli` (NDK 30, 24.6 MB; arm64-v8a also builds), same 3.5 GB emulator. Qwen3.5 2B
installed through `model install` from a local copy of the catalog (Android refuses
`model import` by design); `eval --only translate --limit 5`: 30/30 in the target language,
**peak memory 1.33 GB** (≤ 2 GB). The memory check refused without `--force-load` (R4, phone
observation). Emulator speed (8–15 s first token, 2.5–4.8 tokens/s) is not representative.

**Phone speed estimate**: generation is limited by memory bandwidth. Phones with LPDDR5
(≈ 50–60 GB/s) have about 1.5–2× the bandwidth of the spike laptop (LPDDR3-2133, ≈ 34 GB/s), so
Qwen3.5 2B should reach roughly 10–20 tokens/s on a recent mid/high-end phone, above
SC-008's "5 words per second". Thermal throttling and big.LITTLE scheduling may lower it. To be
verified in 005.

## R4. Memory estimate and check

**Decision**: catalog models carry a measured `mem_required` (peak memory at the default
context, + 10 %, rounded up). Imported models use the conservative estimate:

```
need = file_size + kv_bytes(n_ctx) + max(0.7 × file_size, 512 MiB)
kv_bytes = n_layer_kv × n_ctx × (n_head_kv × (key_length + value_length)) × 2 B   (f16 cache)
```

`n_layer_kv` counts only layers that keep a full-length KV cache (Qwen3.5: `block_count /
full_attention_interval`; Gemma 4: non-shared, non-sliding-window layers); unknown
architectures count all layers (over-estimate). Available memory comes from the `sysinfo` crate
(`available_memory()`: Linux/Android `MemAvailable`, macOS free + inactive + purgeable).
Thresholds as in data-model §4 (load ≤ 0.85 × available, warn up to 1.0 ×, refuse above;
`--force-load` overrides).

**Measured check of the formula** (estimate vs. measured peak, context 4096): Qwen3.5 0.8B
1.07 vs 1.00 GB; 2B 2.13 vs 2.05; 4B 4.58 vs 4.37; Gemma 4 E2B 5.06 vs 4.41; E4B 8.1 vs 5.9.
Never below the measured peak; up to 40 % above for the largest model, which only makes the
check stricter.

Notes: KV caches of these models are small (Qwen3.5 2B at 4096: 50 MB; Gemma 4 E2B: ~30 MB),
because both use mostly linear or sliding-window attention. Most of the overhead is compute
buffers (sized by vocabulary × batch) and CPU-optimized weight copies (repacking).

**Rationale**: FR-008 needs "refuse when clearly insufficient", and an out-of-memory kill on a
phone is worse than a false refusal; `--force-load` covers estimate errors.

**Phone observation (T081, 2026-12-08)**: the catalog's `mem_required` is measured on desktop
at context 4096 (Qwen3.5 2B: 2.4 GB), but the Android build at context 2048 peaked at 1.33 GB
in the emulator, about half; desktop's extra is mostly CPU-specific weight repacking and
larger compute buffers. On the 3.5 GB emulator (1.7 GB available) the check therefore refused
a model that fits, and `--force-load` was needed. A 6–8 GB phone with 2.5 GB+ available
passes. Feature 005 should give catalog entries a phone measurement (e.g. `mem_required` per
device class) once it measures on a real phone.

**Alternatives considered**: reading `/proc/meminfo` and `vm_stat` by hand (two parsers, a
subprocess on macOS); `sysinfo` is maintained, cross-platform, and needs no `unsafe` in our
code (justified in plan Complexity Tracking). llama.cpp's own memory fit check
(`llama_params_fit`) only exists for GPU offload decisions.

## R5. Runtime parameters

**Decision**:
- Threads: physical cores (`sysinfo::System::physical_core_count`), capped at 8; setting
  `model.threads`, option `--threads`.
- Context: desktop 4096, phone 2048 (setting `model.context`).
- Prompt is decoded in batches of at most 128 tokens with a cancel check between batches, so a
  long prompt also stops within one second (llama-cpp-2 does not expose llama.cpp's abort
  callback).
- Translation sampling: temperature 0.2, top-p 0.9; `max_tokens = 2 × input tokens + 64`
  per part (stops endless repetition, edge case).
- Explanation sampling: grammar-constrained (R8), temperature 0.2; retry: greedy.

**Rationale**: the spike used exactly these values and got 60/60 target-language translations
and 15/15 valid JSON explanations across five models. Hyper-threads do not speed up
memory-bound generation.

## R6. Model catalog and downloads

**Decision**: `models.json` (format 1, [schema](contracts/models-catalog.schema.json)) is
compiled into `offlinegloss-core` (`include_str!`) and also published as an asset of the
`dicts-latest`-style release `models-latest`; `model catalog --refresh` fetches it, and the
fetched copy is used when its `generated_at` is newer than the built-in one. Model files are
downloaded **from the publisher's Hugging Face repository, pinned to a commit**
(`https://huggingface.co/<repo>/resolve/<commit>/<file>`), with sha256 checked before use.
Downloads reuse `offlinegloss-remote`'s resumable download (feature 001).

**Measured**: Hugging Face serves `Range` requests through its redirect to the CDN
(`206`, `content-range: bytes 100-199/532517120`), and publishes each file's sha256 (LFS oid)
and size in its API. Pins for v1:

| id | repo @ commit | file | size | sha256 |
|---|---|---|---|---|
| `gemma-4-e2b-q4km` | `unsloth/gemma-4-E2B-it-GGUF` @ `0314792d7f1f7e229411f620751375812bb9faf2` | `gemma-4-E2B-it-Q4_K_M.gguf` | 3106738272 | `740185b21d22ceb83a11c3aa62ad5842ef32c70f6096d756bbee85a1e4ec34b8` |
| `qwen3.5-4b-q4km` | `unsloth/Qwen3.5-4B-GGUF` @ `e87f176479d0855a907a41277aca2f8ee7a09523` | `Qwen3.5-4B-Q4_K_M.gguf` | 2740937888 | `00fe7986ff5f6b463e62455821146049db6f9313603938a70800d1fb69ef11a4` |
| `qwen3.5-2b-q4km` | `unsloth/Qwen3.5-2B-GGUF` @ `f6d5376be1edb4d416d56da11e5397a961aca8ae` | `Qwen3.5-2B-Q4_K_M.gguf` | 1280835840 | `aaf42c8b7c3cab2bf3d69c355048d4a0ee9973d48f16c731c0520ee914699223` |

`mem_required` (R4, measured peak + 10 %): Gemma 4 E2B 5.1 GB, Qwen3.5 4B 5.05 GB, Qwen3.5 2B
2.37 GB (desktop context; on phone the measured peak is 1.4 GB, so the value is conservative
there).

**Rationale**: re-hosting multi-GB files would cost release storage and add nothing: the
commit pin plus sha256 make the download immutable and verifiable (constitution I); a built-in
catalog makes `model catalog` work offline and on first run (SC-001: catalog → install →
translate = 3 commands).

**Alternatives considered**: mirroring models as GitHub release assets (2 GB per-file limit
excludes Gemma 4 E2B; storage/bandwidth); ModelScope as a second source (backlog: useful where
Hugging Face is blocked).

## R7. Chat templates and "thinking"

**Decision**: the model's own chat template (GGUF `tokenizer.chat_template`, Jinja) is rendered
with `minijinja` + `minijinja-contrib` (`pycompat`, `loop_controls`) in `offlinegloss-llama`,
with `add_generation_prompt = true` and `enable_thinking = false`. If rendering fails, fall
back to llama.cpp's built-in template matcher. Any `<think>…</think>` block that still appears
in the output is removed before parsing or printing. No per-model prompt quirks are stored in
the catalog (the dead session's `chat.think_off` field is dropped).

**Measured**: llama.cpp's built-in matcher does not know Gemma 4's new format
(`<|turn>user … <turn|>`): both Gemma models failed with `ffi error -1`. With minijinja both
render correctly (`<bos><|turn>system …<|turn>model`), and Qwen3.5's template with
`enable_thinking = false` already emits the empty `<think></think>` block. After the switch,
all five models worked with the same code.

**Rationale**: templates change with every model family; rendering the shipped template is the
only approach that keeps imported models working without code changes. minijinja is pure Rust,
small, and maintained by the author of Jinja2.

**Alternatives considered**: hard-coding templates per family (breaks on every new family);
llama.cpp's `common` Jinja engine via FFI (not exposed by `llama-cpp-2`).

## R8. Structured word explanation

**Decision**:
- Prompt (core, `PROMPT_VERSION = 1`): system instructions + **one worked example** as a prior
  user/assistant turn + the request: word, its language, optional context sentence, explanation
  language, the **dictionary reference** (top 3 lookup hits, senses truncated to ~600 chars) and,
  when the 001 lookup resolved an inflected form, the base form.
- Output constrained by a **GBNF grammar** generated in core from the explanation schema, with
  fixed key order (`lemma, pos, pronunciation, meaning_in_context, senses, examples, notes`)
  and limits: senses 1–4, examples 0–2, strings ≤ 200 characters, notes ≤ 300; `max_tokens` 400.
- Validation after parsing: `lemma`, `pos` non-empty; at least one sense with ≥ 2 letters that
  does not start with `{` or `[`. Empty optional strings become `None`.
- When the dictionary resolved the word (exact or inflected-form match), the result's `lemma`
  is the dictionary headword, whatever the model said (deterministic, FR-018).
- Invalid → one retry with greedy sampling → still invalid → `Unstructured`: the readable
  fields of the parsed JSON joined as text, or the raw text if it is not JSON (FR-020).
- The explanation is printed when complete (spinner meanwhile); streaming partial JSON stays
  in the backlog.

**Measured**: with a grammar, 15/15 outputs were valid JSON, but valid JSON was not enough:
models put JSON fragments or example sentences into `senses`, or gave the inflected form as
base form, and long free-form fields made explanations slow (170–270 tokens, 17–58 s). The
limits above cut the output to ~120–180 tokens (estimate: 12–17 s for Gemma 4 E2B on the
spike laptop); the validation and lemma rules target the observed failures.

**Rationale**: FR-019/FR-020/SC-005. Grammars are supported by llama.cpp's sampler
(`LlamaSampler::grammar`); the same schema is exported as JSON Schema for engines that take one
(Ollama in 003).

## R9. Evaluation set and language check

**Decision**: eval set **v1** is a JSON file compiled into core: **90 source sentences** (30 per
language, everyday to news register, 6 of them multi-paragraph), each translated into both other
languages → **180 translation items, 30 per direction** (SC-004 requires a 30-sentence sample
per direction), and **30 words** (10 per language, with context sentences; nouns, verbs,
adjectives, an idiom, inflected forms such as `книгами`). `eval --limit N` runs the first N
items per direction/language for quick checks. The report has an empty "rating" column for the
bilingual reviewer (SC-004).

Target-language check (`in_target_lang`): share of letters by script: zh ≥ 70 % Han, ru ≥ 80 %
Cyrillic, en ≥ 90 % Latin (spike: no false results on 60 translations). Shared with
`lang::detect_script` in core.

**Rationale**: FR-026/FR-027; fixed order and versioning make reports comparable. Run time
for the full set with Gemma 4 E2B on the spike laptop: ~8 min translations + ~8 min words.

## R10. Crate layout, threading, cancellation

**Decision**:
- `offlinegloss-core::llm`: `LlmEngine` trait (sync), request/result types, prompts, grammar,
  parsing/validation, chunking, memory check, model catalog/registry, eval set and report.
  No llama.cpp dependency (constitution II).
- `offlinegloss-llama`: `LlamaEngine` implementing `LlmEngine` (load with progress + cancel,
  template rendering, generation loop with cancel checks), GGUF loading only.
- GGUF header reading for import validation and the memory estimate (`general.architecture`,
  attention sizes, chat template present, tensor data within file size) is a small pure-Rust
  reader in core: no new dependency, needed without the `local` feature too (`model import`
  validation, `model info`).
- CLI: generation runs on a dedicated thread; the tokio Ctrl-C handler sets the
  `CancelFlag`; a second Ctrl-C exits at once with 130. Interactive mode keeps the engine in an
  `Option` and drops it after `idle_unload_secs`.
- Android/macOS-specific code: none in this feature beyond cargo features.

**Rationale**: matches the constitution's crate list (`llama`); lets core and CLI tests run
without compiling llama.cpp (`ScriptedEngine`).

## R11. Source language detection

**Decision**: reuse `lang::detect_script`, extended to count letters: Han → zh, Cyrillic → ru,
Latin → en; for mixed text the script with most letters wins (edge case "mixed-language
input"); `--from` overrides. Only zh/en/ru are supported, so script is enough.

## R12. Long texts

**Decision**: split the input at blank lines into paragraphs; group consecutive paragraphs into
parts of at most 1,000 input tokens on desktop (600 on phone) so that prompt + output fit the
context; a paragraph above the limit is split at sentence ends (`。！？.!?…`). Parts are translated in order and joined with
the original paragraph separators; streaming continues across parts. Over 10,000 characters:
usage error stating the limit (spec assumption).

## R13. Testing (constitution V)

**Decision**:
- `ScriptedEngine` (core `test-util`): returns scripted token streams, can delay per token and
  observe the cancel flag. CLI integration tests select it through the hidden cargo feature
  `dev-fixtures` (as in 001) and an environment variable.
- Prompt snapshots (`insta`) for translation and explanation prompts and the generated grammar.
- Parser fixtures recorded from the spike, including the failure cases above (JSON fragments
  in senses, inflected lemma, `", {"` senses).
- Model catalog: schema test plus a test that the built-in catalog parses and every entry is
  pinned to a commit URL.
- Download tests reuse 001's in-process Range-capable HTTP server.
- Real-model smoke job (non-blocking, `workflow_dispatch` + weekly): downloads Qwen3.5 0.8B,
  runs `eval --limit 2` on Linux and a translation-only `--limit 1` on macOS (the hosted macOS
  VM generates about 0.1 tokens/s, R1), and asserts structure only.
- CI builds `offlinegloss-llama` for `aarch64-linux-android` (cargo-ndk) to keep 005 unblocked.
