# Research: More Model Choices (007)

Each item: **Decision / Rationale / Alternatives considered**. Measurements were taken on the
002 spike laptop (Intel i7-8559U, 4 cores / 8 threads, AVX2, 16 GB, Linux, CPU only, 4
threads), 2026-12-09/10, with the eval set v1 of feature 002. Raw files are local in
`target/llm-check/` (not committed). Constitution 1.1.0 (principle VI amended 2026-12-10)
allows translation-only models that run through the same llama.cpp engine.

## R1. MADLAD-400 3B through `llama-cpp-2` (spike)

**Decision**: GO. Run MADLAD-400 3B as a translation-only model through the existing engine,
with an encoder-decoder generation path. The candidate catalog file is the community Q4_K_M
conversion `mtsdurica/madlad400-3b-mt-Q4_K_M-GGUF` (llama.cpp `convert_hf_to_gguf.py` +
`llama-quantize`, b3325), pinned to commit `7f55e827c4c2fd1fdc52893879e18966d2867dba`, file
`madlad400-3b-mt-q4_k_m.gguf`, 1,858,124,864 bytes, sha256
`fc56f16d215db71e856de3c3770974c867e3d95a782d415d4cfabc9fb470b8e4`. Whether it enters the
catalog is decided by SC-004 (FR-014): the target-language check passes, and the reviewer
(2026-12-10, side-by-side review of all 180 items against Gemma 4 E2B) accepted it as a backup
(an overall verdict, as SC-004 asks, not per-item counts): generally good,
with occasional strange errors, weaker than the general models for Russian and Chinese. **It goes
into the catalog as a fast backup translation model, never a default, with a quality note shown
to users** (`note` field, data-model §1): "Fast, but a bit weaker than the general models for
Russian and Chinese; may drop details. Good as a backup." 

**How it runs** (throwaway spike program outside the workspace, `llama-cpp-2 =0.1.161`, the
project's pin, deleted after the measurements):
- Input is `<2{to}> {text}` (MADLAD's target-language tag; no chat template, no system prompt).
  The source language is not needed.
- `ctx.encode(batch)` with the whole input (all tokens in one micro-batch, `n_ubatch` ≥ input
  tokens), then `decode` from `model.decode_start_token()` (= 0), greedy, one token at a time
  until end-of-generation. Output streams token by token like the chat path.
- Context 1024 tokens is enough: pieces are ≤ 200 input tokens (R7).

**Measured** (full eval set v1, 180 translation items, 4 threads):

| | MADLAD-400 3B Q4_K_M | Gemma 4 E2B (002 default), same set |
|---|---|---|
| Load | 1.4–2.1 s | 1.5 s |
| Peak memory (VmHWM) | 3.26 GB | 4.4 GB |
| First token (median) | 0.33–0.37 s | 1.4–1.6 s |
| Tokens/s (median) | 8.2–9.3 | 10.3–11.1 |
| Median time per sentence | 1.5–2.5 s | ~3 s |
| In target language | 168/180 whole-text; 46/46 after sentence splitting (see below) | 180/180 |

- The 12 misses are exactly the six multi-paragraph texts (items 29 and 30 of each
  language), sent whole. The model is sentence-level: it repeats and loops on long input
  ("晚上晚上晚上…", "We had a great time. We had a great time…"). The same texts split into 23
  sentences gave 46/46 correct translations without loops. Hence R7.
- Quality, read by hand against Gemma 4 E2B: often equal ("Ученые обнаружили новый вид лягушки
  в тропическом лесу" — identical), but MADLAD drops or flattens content more often: 这家饭馆的饺子很好吃
  → "The food is delicious." (dumplings lost); "helpful" → «полезны» (useful); en→zh word order
  "请尽快给我打电话,你到达机场。"; names invented for 老字号 ("Олд Зиг"). Chinese punctuation comes out
  as ASCII (`,` `?`). Output starts with a space, and sometimes contains HTML entities (`&lt;`,
  `&gt;`), a trait of its web training data.
- Its strengths are speed to first words (4× faster than Gemma 4 E2B) and memory (fits the
  8 GB tier, R3).

**Post-processing**: trim leading whitespace; decode the five basic HTML entities (`&lt; &gt;
&amp; &quot; &#39;`); keep punctuation as produced.

**Rationale**: the only permissively licensed (Apache-2.0) translation-only model of good
quality that llama.cpp can run; the binding already has the encoder API, so no new
dependency.

**Alternatives considered**:
- `cstr/madlad400-3b-mt-GGUF` (2026): a ggml conversion for CrispASR, not llama.cpp metadata.
- `google/madlad400-3b-mt`'s own `model-q4k.gguf`: candle format, missing llama.cpp metadata.
- Converting ourselves from `google/madlad400-3b-mt` (11.8 GB safetensors) and hosting the GGUF
  as a release asset: reproducible, but means re-hosting a model; kept as the fallback if the
  community file turns out to be broken.
- MADLAD-400 7B/10B: better on paper, 2–3× larger and slower; not measured. Users can import them.

**Full eval with the CLI (T043, 2026-12-14, 16 GB CPU laptop, eval set v1, one sentence per
request):** 30/30 in the target language in every direction; median first token 325–361 ms;
median 8.9–9.4 tokens/s. SC-004 holds (≥ 95 % in the target language, first token ≤ 2 s); the
reviewer verdict above stands. The catalog entry now has `speed.cpu` 9.1 (Apple 18.2,
estimated as for the other models) and `ttft_ms.cpu` 340.

## R2. Larger general models (16 GB tier)

**Decision**: the 16 GB tier gets **Gemma 4 E4B** as its catalog entry (opt-in, not a default).
**Qwen3.5 9B** is not added to the catalog; users can still `model import` it. The catalog
stops at the 16 GB tier (decided 2026-12-10: larger models are too much for this app's use);
users with more memory can import bigger models (e.g. Gemma 4 26B-A4B) themselves.

Qwen3.5 4B (already in the catalog from 002) gets the note "Strong for Chinese." (reviewer,
2026-12-10, from the Chinese→English and Chinese word results).

**Measurements** (full eval set, 180 translations + 30 explanations, this 16 GB laptop, CPU,
`--force-load` because available memory was below the check; peak = VmHWM of the process):

| Model | In target language | Dictionary match (zh / ru) | Median tok/s | Median TTFT | Explain median | Total | Peak RSS |
|---|---|---|---|---|---|---|---|
| Gemma 4 E2B (002 default) | 180/180 | 10/10 / 8/8 | 10.3–11.1 (median 10.8) | 1.4–1.6 s (median 1514 ms) | 24–27 s | 20.9 min | not recorded |
| Qwen3.5 2B (002) | 178/180 | 10/10 / 8/8 | 11.9–12.8 (median 12.4) | 1.06–1.10 s (median 1081 ms) | 20–24 s | 17.4 min | not recorded |
| Qwen3.5 4B (002) | 179/180 | 10/10 / 7/8 | 5.7–6.2 (median 6.0) | 2.7–2.8 s (median 2783 ms) | 46–52 s | 39.5 min | not recorded |
| Gemma 4 E4B | 180/180 | 10/10 / 8/8 | 6.1–6.3 (zh→en 4.3) | 2.7 s (zh→en 5.1 s) | 38–46 s | 37.3 min | 5.32 GiB |
| Qwen3.5 9B | 179/180 | 8/10 / 5/8 | 3.6–3.9 | 4.9–5.1 s | 85–89 s | 69.0 min | 5.75 GiB |

- Gemma 4 E4B: no misses; explanations as good as E2B's or better (e.g. `успеть`: "to have time; to
  manage, succeed; to arrive in time; to catch"). It is "usable" speed here (R4), roughly 1.8×
  slower than E2B. Reports: `20261210T110458Z-gemma-4-e4b-q4km`.
- Qwen3.5 9B: one translation left an English word (`… дружелюбны и helpful.`); the lemma for
  `child` came back as `children`, with a mixed-script `dети`; several senses are glosses
  rather than meanings (`успеть: in time; succeed`). The dictionary misses (`图书馆`, `吃醋`,
  `лучше`, `окна`) are partly due to the strict checker, but the quality is not better than E4B.
  At under 4 tok/s it is "slow" here, and it uses more memory. Reports:
  `20261210T114226Z-qwen3.5-9b-q4km`.

**Maintainer review (T021, SC-002, 2026-12-14)**, side by side in `target/llm-check/e4b-review.md`:
E4B is mostly the same as E2B and sometimes better, but less stable. It sometimes gives
slightly imprecise translations. E2B is plainer but steadier: even a translation that is not
excellent is correct. Verdict: about as good overall, not a clear improvement. E4B stays in the
catalog as an opt-in 16 GB model, never a default, with the note "Sometimes better
explanations; translations can be less precise than Gemma 4 E2B." (FR-020).

**Rationale**: E4B is the only measured model that improves on the defaults at an acceptable speed
on a 16 GB machine. A catalog entry that is slower and weaker than another 16 GB entry would only
confuse users (FR-002). Models above the 16 GB tier are out of scope for the catalog.

**Alternatives considered**: list Qwen3.5 9B as a second 16 GB choice (rejected: slower and weaker
than E4B, see above); add Gemma 4 12B with estimated figures only (rejected: it
could not be measured here, and SC-003 needs speed figures within 2× of measured).


Candidates, all Apache-2.0, Unsloth GGUF builds pinned to commits:

| Model | File (Q4_K_M) | Tier (data-model §2) | Measured here |
|---|---|---|---|
| Gemma 4 E4B | 4.98 GB (`gemma-4-E4B-it-GGUF` @ `bfc15c3`) | 16 GB | full eval: **catalog** |
| Qwen3.5 9B | 5.68 GB (`Qwen3.5-9B-GGUF` @ `3885219`) | 16 GB | full eval: import only |
| Gemma 4 12B | 7.12 GB | 16 GB (borderline) | no: estimated need (~10 GB) exceeds the 5–7.6 GB available on this laptop |
| Gemma 4 26B-A4B (MoE, 4B active) | 16.95 GB (UD-Q4_K_M) | >16 GB | no: out of scope (import only) |
| Qwen3.5 35B-A3B (MoE, 3B active) | 22.0 GB | >16 GB | no: out of scope (import only) |

## R3. Size tiers and "suitable for this machine"

**Decision**: derive the tier and suitability from `mem_required` (data-model §2):
`fit_ram = mem_required / 0.85 + 2.5 GiB`. A model is suitable if `fit_ram ≤ total RAM`.
Nothing is stored in the catalog.

**Rationale**: FR-004 requires that a suitable model never triggers the load-time warning on an
idle machine. The load check passes without a warning when need ≤ 0.85 × available (002, R4).
The 2.5 GiB reserve for an idle desktop session is an assumption, to be checked by the
quickstart on real 8/16 GB machines; this laptop, with a full desktop session, browser and
editor open, had 5–7.6 GiB of 15.5 GiB available during the 002/007 runs, which is why the
load check, not the catalog mark, remains the guard at load time. For 002's models: Qwen3.5 2B → 5.3 GiB
(8 GB tier), Gemma 4 E2B → 8.5 GiB (16 GB tier; on an 8 GB machine it would warn, which 002's
`0.6 × total` rule wrongly allowed at 8.5 GB), MADLAD-400 3B (3.6 GB: the measured 3.26 GB + 10 %, as in 002) → 6.4 GiB (8 GB tier).

**Alternatives considered**: keep 002's `0.6 × total` rule (too strict for 32 GB, too loose
around 8 GB); measure available memory at catalog time (changes with whatever is open, so the
catalog marks would flicker).

## R4. Speed expectations

**Decision**: the catalog stores the median generation tokens/s and first-token time from the
full eval on two reference machine classes: `cpu` (the 4-core laptop) and `apple` (Apple Silicon,
16 GB). The CLI shows the figure for this machine's class, as words/s ≈ 0.75 × tokens/s, with
a class: fast ≥ 8, usable 4–8, slow < 4 tokens/s.

**Apple figures are estimates** (`apple_estimated: true`) in the first release; the maintainer
measures them on an Apple Silicon Mac after it and updates `models-v2.json` (no new binary needed).
The hosted macOS runner is a VM with an emulated GPU (002 research R1). The estimate uses
memory bandwidth, which limits generation speed: M1/M2 base ≈ 68–100 GB/s vs the laptop's
≈ 34 GB/s, so roughly 2× the `cpu` figure. SC-003 (within 2×) is therefore only claimed for
`cpu` until measured.

**Alternatives considered**: a quick benchmark on the user's machine before showing the
catalog (seconds of load + generation per model: too slow and needs the model downloaded);
scaling by core count (generation is memory-bound, so cores mislead).

## R5. Model roles

**Decision**: keep `model.active` as the general model and add `translate.model`
(data-model §3). `model use` assigns by kind, with `--for translate|explain|both`.
Explanation always resolves to a general model.

**Rationale**: 002's single active model keeps working unchanged (empty `translate.model`), so
002 configs and scripts need no migration. A user can also pick a different general model for
translation, e.g. a larger model for translating and a small one for explaining.

**Per-language rules** (added 2026-12-10, FR-017): the eval shows that the best model depends on
the language (Qwen3.5 4B for Chinese: natural zh→en, 10/10 Chinese words with fresh examples;
Gemma for Russian/English), so `model.by_language` maps a language to a model. Rules match the
request's languages, source first; unmapped languages fall through to the roles above, so a user
maps only the language that needs a special model. In an interactive session a rule can change
the model between requests: the session unloads the old model and loads the new one (one model in
memory, 002; load takes about 1.5–2 s on the laptop). Considered: target-first matching (rejected:
understanding the source matters more for reading); a per-pair table (rejected: 6 entries for 3
languages, more than users need).

**Alternatives considered**: a list of role → model in config (more general, no current need);
choosing the translation model automatically when one is installed (surprising, and it hides
the quality trade-off of R1).

## R6. Phones

**Decision**: no change on Android in this feature. Larger tiers are `recommended_for:
["desktop"]`. MADLAD-400 3B is not offered on phones until feature 005 measures it on a real
phone (its 3.3 GB peak is above 002's 1.4 GB phone default).

## R7. Splitting input for translation-only models

**Decision**: for `lang_tag` models, split paragraphs into sentences at `。！？.!?` (keeping
the punctuation) and send **one sentence per request**; a sentence over 200 input tokens is cut
at that limit. Pieces are translated in order, and sentence spaces and paragraph breaks are
kept, as in 002's chunking (R12 there).

*Revised 2026-12-14 (T044):* the first version packed consecutive sentences into pieces of
≤ 200 tokens. With the real model, two packed Chinese sentences lost the second one
(上周末，我和朋友去了一趟杭州。我们在西湖边散步，还坐船游览了湖心岛。 → "Last weekend, I and a friend
went to Hangzhou."), while each sentence alone was translated in full. The spike's 46/46
result was also measured one sentence at a time. Each extra request costs about 0.35 s of
first-token time.

**Rationale**: R1 — whole paragraphs make MADLAD loop; single sentences are fine.

## R8. Evaluation of translation-only models and comparison

**Decision**: translation-only models run the 180 translation items only. The report and
summary say explanations are not supported. Every eval run also writes `<stem>.summary.json`,
which `eval compare` reads (data-model §5, contracts/cli.md).

**Rationale**: comparing needs the header (model, set version) and per-direction figures. The
002 JSONL has one line per item and no header, so a separate summary file adds what is needed
without changing the JSONL format.

**Alternatives considered**: a header line in the JSONL (changes the 002 format that scripts
may read); parsing the Markdown report (fragile).

## R9. Catalog compatibility with 002 binaries

**Decision**: publish format 2 as `models-v2.json` (the 007 built-in copy and default URL),
and keep `models.json` (format 1) in the same `models-latest` release, generated from format 2
with general models only and without the new fields.

**Rationale**: 002's `CatalogModel` has `#[serde(deny_unknown_fields)]` and accepts only
`format: 1`, so any new field in `models.json` would make `model catalog --refresh` fail for
002 users.

## R10. Other models considered (2026-12-09)

**Tower+ 2B** (Unbabel, Gemma 2 based): license CC-BY-NC-SA-4.0 (Hugging Face model card);
22 languages including zh and ru. Community GGUF `DZgas/Tower-Plus-2B-GGUF`, Q4_K_M, commit
`2645e223`. Imports into the 002 CLI as-is (chat template works). Full eval: 180/180 in the
target language, first token 1.4 s, ~10 tokens/s (like Gemma 4 E2B); translations good, at
times dropping politeness ("Could you tell me where…" → «Где находится…»). Explanations
structured 30/30 but 7/30 gave only the part of speech as the sense (图书馆 → "名词"), and
English words got Russian base forms. **Not in the catalog** (non-commercial license); it can be
imported as a translation model under R5.

**NLLB-200** (Meta, CC-BY-NC-4.0, "not for production") and **M2M-100** (Meta): not supported by
llama.cpp (a second runtime is excluded by the constitution); NLLB is also non-commercial.

**Ollama**: runs decoder-only models (Tower can run there), not T5/M2M models; relevant to
feature 003's remote engine, not here.
