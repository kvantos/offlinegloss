# OfflineGloss — Architecture Plan (background for specs; constitution and specs take precedence)

## Context
Greenfield repo (only LICENSE/README/.gitignore). Goal: an offline-first, privacy-first
translation + dictionary app for **zh / en / ru**, pure Rust, Slint GUI, local GGUF models via
llama.cpp, with an optional home server (own model or Ollama). Single developer, MIT.

Decisions from Q&A:
- Dictionaries: **both** a curated downloadable catalog *and* import of user files (StarDict first).
- Dictionary-only mode **never** translates sentences (no small MT engine, ever).
- Android local LLM target: **6–8 GB RAM** devices (~1.5–4B models, Q4).
- Word lookup: **separate search box only** (no tap-a-word in text).
- Server: **LAN, plain HTTP + bearer token**; remote access documented via Caddy/Tailscale; client accepts `https://` URLs. No built-in TLS.
- Android entry points: **Share target** (ACTION_SEND text/plain) + **Copy result**.
- No history sync. A Mac is available (for testing/signing; CI can still build macOS).
- Writing tools (added 2026-12-10, features 008/009): the maintainer works with texts, so the app
  also analyzes and improves the user's own English writing (readability highlights, intent
  templates, tone, missing parts) and finds other ways to say things (synonyms, idioms, phrasal
  verbs). Suggestions with reasons only, never a silent full rewrite. Core + CLI first, GUI tabs
  in 004. Built in 008: fixed rules in `core::write` (no model, no network) and a model part of several
  small requests that only copy words of the text, which core then checks; also in the API and MCP.

---

## 1. Architecture overview

```
offlinegloss/
├─ crates/
│  ├─ core/      offlinegloss-core   – domain types, dictionaries, normalization, prompts,
│  │                                   history/favorites, settings, catalogs, Backend trait,
│  │                                   DictOnlyBackend, LlmBackend<E>, API wire types, MockBackend (feature)
│  ├─ llama/     offlinegloss-llama  – LlmEngine impl over llama.cpp (llama-cpp-2); features: metal, vulkan
│  ├─ remote/    offlinegloss-remote – RemoteBackend: HTTP client for the OfflineGloss server
│  ├─ server/    offlinegloss-server – axum app (library) + OllamaEngine
│  ├─ cli/       binary `offlinegloss` – lookup/translate/explain/dict/model/eval + `serve`
│  └─ gui/       offlinegloss-gui    – Slint app; desktop bin + Android cdylib
├─ tools/dictbuild/   builds curated .ogdict files + catalog.json (not shipped)
├─ android/           minimal Gradle wrapper project (manifest, signing; no Java UI)
└─ docs/              api.md, server-setup.md (LAN, Caddy, Tailscale), spikes/
```

```mermaid
graph TD
  core[core<br/>types · dict · prompts · storage · Backend trait]
  llama[llama<br/>llama.cpp engine] --> core
  remote[remote<br/>server client] --> core
  server[server<br/>axum + Ollama engine] --> core
  server -. optional feature .-> llama
  cli[cli: offlinegloss] --> core
  cli --> remote
  cli -. feature local .-> llama
  cli -. feature serve .-> server
  gui[gui: Slint] --> core
  gui --> remote
  gui -. feature local .-> llama
```

Two abstraction levels (key design point):
- **`LlmEngine`** (low level): "generate from chat messages with sampling + optional JSON schema → token stream".
  Impls: `LlamaEngine` (llama crate), `OllamaEngine` (server crate), `ScriptedEngine` (tests).
- **`Backend`** (high level, what UIs use): lookup / translate / explain.
  Impls: `DictOnlyBackend`, `LlmBackend<E: LlmEngine>` (prompts + dictionary grounding, in core),
  `RemoteBackend`, plus `FallbackBackend` wrapper.
  The server is just `LlmBackend<LlamaEngine | OllamaEngine>` behind HTTP, so prompts live in **one place** (core).

Core has no UI, no HTTP, no C++ deps → builds and tests fast everywhere.

### Text structure and languages (added in 011)

`core::structure` divides a text into sentences and paragraphs, repairs raw text and proposes paragraph
breaks, with fixed rules and no model. `core::write` and the `text …` commands use it. It does not know
`write` or `llm`, and no language is named outside `structure/lang/`; a test checks both.

**To add a language**, for example Spanish:

1. Write `crates/core/src/structure/lang/es.json`: common words, abbreviations, caption words, word parts
   that keep their hyphen. `lang/mod.rs` explains every field (`Words`).
2. Write `lang/es.rs` with one `Language` value: script, end marks, letters it does not have, how topics
   are compared, and the functions it supports. With `supports` a language can start with sentences
   only; the program then names what is missing.
3. Register it: `mod es;` and one entry in `Languages::builtin()` in `lang/mod.rs`.
4. Add a text you may publish to `crates/core/tests/fixtures/structure/` and its name to the lists of the
   tests `structure_repair.rs`, `structure_breaks.rs` and `structure_speed.rs`. They measure the same
   targets for every language.

`crates/core/tests/structure_made_up.rs` does steps 1 to 3 with a made-up language and shows that nothing
else has to change. Two languages of one script are told apart by the share of common words
(`common_share`) or by their letters (`other_letters`). Style, spelling and grammar are not part of this:
their rules are in `write/en/`.

## 2. Key technology choices

| Area | Choice | Why | Alternative |
|---|---|---|---|
| llama.cpp bindings | **`llama-cpp-2`** (utilityai/llama-cpp-rs) | Most actively maintained, builds llama.cpp from source via cmake (works with NDK), Metal/Vulkan features, sampler chain incl. GBNF grammar, chat templates from GGUF | `llama_cpp` (edgenai) – less maintained; or spawning `llama-server` (impossible on Android) |
| Async runtime | **tokio** | De-facto standard; axum/reqwest need it | smol (no benefit here) |
| Server HTTP | **axum** | Tower ecosystem, SSE built in, easy in-process testing | actix-web |
| HTTP client | **reqwest + rustls** | No OpenSSL → painless Android/macOS cross builds | ureq (sync, no streaming ergonomics) |
| Storage | **SQLite via `rusqlite` (bundled)** for history/favorites **and dictionaries** | One query engine; indexes for prefix search; single file per dictionary | redb/sled (no SQL, more custom code) |
| Config | **TOML** (`serde` + `toml`), paths via `directories` (desktop) / `internal_data_path()` (Android) | Human-editable, especially for the server | settings table in SQLite |
| Prompt templates | plain `include_str!` + `{placeholder}` substitution | Few templates; zero deps | `minijinja` if templates grow logic |
| Errors | `thiserror` in libs, `anyhow` in bins | Standard | — |
| Lang detect | script heuristic (Han→zh, Cyrillic→ru, Latin→en) | Sufficient for 3 languages | `whatlang` |

**Dictionary formats**
- Internal format: `.ogdict` = SQLite file (`meta`, `entries(id, headword, key_norm, pinyin_key, pos, body_json)`, `forms(form_norm → entry_id)`).
- Import first: **StarDict** (.ifo/.idx/.dict[.dz], converted to `.ogdict` at import). Next: **DSL (ABBYY Lingvo)** — very common among Russian users. MDict later/maybe.
- Curated catalog (built by `tools/dictbuild`, hosted as GitHub Release assets + `catalog.json` with sha256):
  CC-CEDICT (zh↔en), Kaikki/Wiktionary extracts (en, ru, zh; includes **inflected forms** → solves
  Russian lemmatization "книгами→книга" without a morphology engine), OpenRussian (ru↔en).
  Data licenses (CC BY-SA) are separate from the MIT code; the app shows attribution per dictionary.
- Normalization: lowercase, NFC, strip Russian stress marks, ё→е key, toneless pinyin key, simplified+traditional both indexed.

**Model management**
- `models.toml` catalog (shipped in app, overridable remotely): name, HF URL, sha256, size, min RAM, recommended per platform.
  Candidates to evaluate in M0: Qwen3 1.7B/4B, Gemma 3 1B/4B (strong zh/en/ru). Catalog is data, not code.
- Download with reqwest, HTTP Range resume, sha256 verify, atomic rename; "import local .gguf" on desktop.
- Before loading: compare model size + context KV estimate vs available RAM; warn/block.

## 3. Backend trait (sketch)

```rust
pub type EventStream<T> = BoxStream<'static, Result<T, BackendError>>;

pub trait Backend: Send + Sync {             // dyn-compatible: no async fn
    fn kind(&self) -> BackendKind;           // Local | Remote | DictOnly
    fn capabilities(&self) -> Capabilities;  // { translate, explain, streaming }
    fn status(&self) -> watch::Receiver<BackendStatus>; // Idle | Loading{pct} | Ready{model} | Unavailable{reason}
    fn lookup(&self, req: LookupRequest) -> BoxFuture<'static, Result<LookupResult, BackendError>>;
    fn translate(&self, req: TranslateRequest, cancel: CancellationToken) -> EventStream<TranslateEvent>;
    fn explain(&self, req: ExplainRequest, cancel: CancellationToken) -> EventStream<ExplainEvent>;
    fn prepare(&self, cancel: CancellationToken) -> BoxFuture<'static, Result<(), BackendError>>; // optional preload
    fn release(&self);                      // unload model (low memory / idle)
}

pub enum TranslateEvent { Delta(String), Done(Translation) }
pub enum ExplainEvent  { Dictionary(Vec<DictEntry>), Delta(String), Done(Explanation) }

pub trait LlmEngine: Send + Sync {
    fn generate(&self, req: GenRequest /* messages, sampling, json_schema: Option<Schema> */,
                cancel: CancellationToken) -> EventStream<String>;
    fn status(&self) -> watch::Receiver<BackendStatus>;
}

#[derive(thiserror::Error)]
pub enum BackendError {
    Unavailable { reason: String },   // server down, no model installed → triggers fallback
    Cancelled,
    ModelLoad(String), InsufficientMemory { need_mb: u64, have_mb: u64 },
    Unauthorized, Busy { retry_after_s: u32 }, Timeout,
    InvalidOutput { raw: String },    // JSON failed validation after retry
    Unsupported(&'static str),        // e.g. translate on DictOnly
    Internal(String),
}
```
- **Cancellation**: `tokio_util::CancellationToken`; llama loop checks it per token; dropping the stream also cancels (drop guard). Model load cancel via llama.cpp's progress callback returning `false` (verify in M0 spike).
- **Lazy load**: `LlamaEngine` state machine `Unloaded → Loading → Loaded | Failed`; load on first request (or `prepare()` when user opens Translate); unload on idle timeout and Android low-memory events. Inference runs on a dedicated OS thread, tokens via channel.
- **Fallback**: `FallbackBackend { primary, dict_only }` — on `Unavailable`/`Timeout`, `lookup` falls back transparently and results carry `degraded: Some(reason)`; translate returns `Unavailable` (dict-only never translates). Background health check every 30 s restores primary. UI shows status chip.

## 4. Server API (v1)

Base path `/v1`, JSON, `Authorization: Bearer <token>` on everything except `/v1/health`.

| Method | Path | Body / query | Response |
|---|---|---|---|
| GET | `/v1/health` | — | `{status, server_version, api_version:1}` |
| GET | `/v1/info` | — | `{engine:{kind:"llama"\|"ollama", model}, languages:["zh","en","ru"], dictionaries:[{id,name,langs,license}], capabilities}` |
| GET | `/v1/dict/lookup` | `q, from, to?, limit?` | `{entries:[DictEntry]}` |
| GET | `/v1/dict/suggest` | `q, lang, limit?` | `{suggestions:[string]}` |
| POST | `/v1/translate` | `{text, from:"auto"\|lang, to, stream?:bool}` | `{translation, detected_from}` or SSE |
| POST | `/v1/explain` | `{word, from, to, context?, stream?:bool}` | `{dictionary:[DictEntry], explanation}` or SSE |
| POST | `/v1/write/check`, `/v1/write/wordings` | added in 008, see [api.md](api.md) | findings with reasons, or SSE; other wordings |

- **Streaming**: SSE when `stream:true` (or `Accept: text/event-stream`): events `dictionary`, `delta {text}`, `done {…full result…}`, `error {code,message}`. Non-streaming mode stays first-class so simple clients (KOReader Lua, old Android) need no SSE. Cancel = close connection.
- **Errors**: HTTP status + `{error:{code:"model_unavailable"|"unauthorized"|"busy"|…, message}}`; stable codes.
- **Concurrency**: semaphore (1 for local llama, configurable for Ollama); queue full → 503 + `Retry-After`.
- **Auth**: token auto-generated on first `serve`, stored in server config, printed at startup; constant-time compare. `--no-auth` only allowed when bound to 127.0.0.1.
- **Versioning**: path version; only additive changes within v1; `api_version` in `/health`.
- Wire types live in `core::api` (shared by server and RemoteBackend → no drift). Docs: hand-written `docs/api.md` with curl examples (OpenAPI generation = later, flag as optional).
- **Discovery**: manual address + "Test connection" in v1. mDNS (`_offlinegloss._tcp`, `mdns-sd`) is a later nice-to-have — Android needs a Wi-Fi MulticastLock via JNI, not worth it for MVP.

## 5. GUI screens and flows

- **Header status chip** (all screens): `Local · Qwen3-4B ready` / `Loading 42% [Cancel]` / `Server · connected` / `Dictionary only (server unreachable)`.
- **Translate**: language pair (auto-detect source, swap), multiline input, Translate / Cancel, streaming output, Copy, ☆ favorite. In dict-only mode: button disabled with explanation + link to settings. Single-word input → hint "Look up in dictionary".
- **Dictionary**: search box with prefix suggestions (pinyin and inflected forms accepted), entries grouped by dictionary, optional "context sentence" field, **Explain with AI** button (streams structured explanation below the instant dictionary entry). Copy, ☆.
- **History / Favorites**: list with search, filter ☆, delete, clear all; toggle "save history" in settings.
- **Writing** (008): editor with colored highlights (long/complex, hard to read, simpler word,
  adverb/passive/filler, grammar/clarity/style), a readability summary, an intent picker (email,
  request, report…) and audience/tone picker; side panel lists suggestions with the reason; each
  can be accepted or dismissed, or the user edits the text directly.
- **Phrases** (009): search box for a word or an idea; results grouped as synonyms, alternative
  phrasings, idioms, phrasal verbs, sayings, each with meaning, register and an example; copy.
- **Settings**: Backend (Local / Server / Dictionary only); Server (URL, token, Test); Models (catalog with size + "fits your RAM" badge, download/progress/cancel/delete, active model, import file on desktop); Dictionaries (catalog download, import StarDict/DSL, enable/order); default languages; theme; About + data licenses.
- GUI logic in plain-Rust view-model modules (testable without Slint); Slint `.slint` files only bind properties/callbacks. Tokio runtime on a background thread; UI updates via `slint::invoke_from_event_loop`.

**Android specifics**
- Soft keyboard: verify Slint's Android backend resizes/scrolls for the IME and window insets (M0 spike).
- Storage: models/dictionaries in app-internal storage (no permissions; mmap'd GGUF). File import from device = SAF via JNI → defer; in-app catalog download first.
- Lifecycle: android-activity events — save UI state on pause; release model on `LowMemory`/trim; downloads only while in foreground with Range resume (a foreground service would need Java).
- Memory: read `/proc/meminfo` (MemAvailable) before load; default to smaller context (2–4k) on Android.
- Share target: `ACTION_SEND text/plain` intent filter in manifest; read `Intent.EXTRA_TEXT` via JNI at start. NativeActivity doesn't forward `onNewIntent` → use default launch mode (new task per share) or verify alternatives in spike.
- Copy: Slint has no public programmatic clipboard-set API → desktop `arboard`, Android `ClipboardManager` via JNI (small helper in gui).
- Back button handling → navigate back between screens.
- ABIs: arm64-v8a (+ x86_64 for emulator). llama.cpp CPU-only (NEON/i8mm) at first; Vulkan/OpenCL later.

## 6. Prompting strategy

- Use the GGUF's own chat template (llama.cpp `apply_chat_template`); Ollama `/api/chat`. Disable "thinking" modes (Qwen3 `enable_thinking=false`).
- **Translate**: plain text output (streams naturally, no JSON needed). System: professional translator, source→target, "output only the translation, preserve formatting and line breaks". Low temperature (0.2), post-process: trim, strip wrapping quotes/"Translation:" prefixes. Long texts split by paragraph.
- **Explain**: grounded on dictionary entries (passed in the prompt → fewer hallucinations), optional context sentence. Output **JSON** with a small schema:
  `{lemma, pos, pronunciation?, meaning_in_context?, senses:[{gloss}], examples:[{source, translation}], grammar?, usage_notes?}`.
  Constrained locally by a **GBNF grammar** (hand-written or generated from the schema), on Ollama via `format: <json schema>`. Validate with serde; on failure retry once at temperature 0, then show raw text in an "unstructured" fallback view.
  First version: show spinner + raw deltas, render when `Done`; tolerant partial-JSON rendering = later polish.
- Templates versioned (`prompt_version` stored with history items) and snapshot-tested.

## 7. Build & distribution

| Target | Build from Arch? | Notes |
|---|---|---|
| Linux x86_64/aarch64 | yes | AUR (`offlinegloss`, `offlinegloss-git`, ships systemd user unit for `serve`), tarball; Flatpak (vendored crates via flatpak-cargo-generator) in M5 |
| Android arm64 | yes | SDK + NDK (pinned), `cargo-ndk` + minimal Gradle project (manifest control, signing, F-Droid-friendly). APK on GitHub Releases (+Obtainium), F-Droid submission (builds from source; llama.cpp from source is fine) |
| macOS arm64 | **no** — needs macOS (Metal/Xcode SDK); osxcross not worth it | Build in GitHub Actions `macos-latest` (arm64); `.dmg` via `cargo-bundle`/hdiutil. Signing + notarization needs Apple Developer account ($99/yr); otherwise unsigned dmg + Homebrew cask with instructions. Use your Mac for manual testing |

CI (GitHub Actions, free for public repos): fmt + clippy + tests on Linux (core/server without llama for speed; separate job with `--features local`); macOS build; Android build via cargo-ndk; release workflow on tags producing all artifacts. `Swatinem/rust-cache` + sccache (llama.cpp C++ build is slow).

## 8. Milestones

**M0 — Spikes (1–2 weeks)**. Done when `docs/spikes/*.md` records go/no-go for:
(a) llama-cpp-2 on Arch and on a real arm64 Android device (tok/s for ~1.7B and ~4B Q4), load cancel;
(b) Slint on Android: TextEdit + soft keyboard + reading share intent + clipboard via JNI;
(c) JSON-grammar output quality of candidate models on 20 zh/en/ru samples.

**M1 — MVP: core + CLI + dictionaries + local backend**. Done when, offline on Arch:
`offlinegloss lookup 图书馆`, `lookup книгами` (→книга), `lookup tushuguan` work; `dict install cc-cedict`, `dict import x.ifo`;
`model download qwen3-1.7b` with resume + sha256; `translate --to ru "…"` streams and Ctrl-C cancels; `explain` returns valid JSON;
history stored; CI green.

**M2 — Server**. Done when `offlinegloss serve` works with both its own model and Ollama; API v1 + SSE + token documented in `docs/api.md` with working curl examples;
CLI `--server URL` uses `RemoteBackend`; stopping the server makes the CLI fall back to dictionary-only with a warning; same integration suite passes against both engines (mock in CI).

**M3 — Desktop GUI (Linux Wayland + macOS)**. Done when all five screens work with Local/Server/Dict-only switching at runtime, status chip and fallback visible, model + dictionary manager functional; CI produces AUR PKGBUILD-ready tarball and `.dmg`.

**M4 — Android**. Done when the APK on a 6–8 GB device does dictionary lookup, server mode, and local translation with a ~1.7–4B model; share-to-app and copy work; survives rotation/background/low-memory without crash; APK built in CI.

**M5 — Distribution & polish**. Flatpak, F-Droid listing, DSL import, mDNS (optional), partial-JSON streaming, Vulkan/OpenCL on Android (optional).

## 9. Risks & unknowns

1. **llama.cpp on Android via Rust** — NDK cmake integration in `llama-cpp-2`, binary size, CPU feature flags (i8mm/dotprod), thermal throttling. Mitigation: M0 spike; server mode is a full fallback on Android.
2. **Slint on Android** — less mature than desktop: IME/insets, text selection, intents, clipboard need JNI. Mitigation: M0 spike; keep JNI in one small module.
3. **Model RAM vs quality** — 4B Q4 ≈ 2.5 GB + KV cache; Android may kill the app. Mitigation: RAM checks, small context on mobile, catalog "fits" badges, quick unload.
4. **Small-model zh↔ru quality** — weaker than en pivots. Mitigation: M0 eval; recommend server mode for heavy use; optional pivot through English (later, measured).
5. **Structured output** — schema-constrained JSON from 1–2B models can still be semantically poor. Mitigation: small schema, dictionary grounding, retry + raw fallback.
6. **Cross-compilation / build times** — C++ llama.cpp in every target. Mitigation: feature-gate `llama`, cache, macOS only in CI.
7. **Dictionary data licensing** (CC BY-SA attribution, share-alike for derived .ogdict files) — keep build pipeline and attribution explicit; data hosted separately from code.
8. **Apple signing cost** — unsigned dmg acceptable initially.

## 10. Testing strategy

- **core unit tests**: normalization (ё/stress/pinyin/trad-simp), StarDict + DSL parsers with tiny committed fixtures, `.ogdict` lookups, history store, settings round-trip, language detection.
- **Prompt snapshot tests** (`insta`): rendered prompts per template/version.
- **Parsing tests with recorded outputs**: real raw model outputs (good, truncated, malformed) stored as fixtures → assert parser/repair/fallback behavior. This is where LLM correctness is tested — deterministically.
- **MockBackend / ScriptedEngine** (core `test-util` feature): scripted deltas, delays, errors, cancellation → used by view-model tests and server tests.
- **Server**: axum `oneshot` tests for every endpoint, auth, SSE framing, 503 busy, client-disconnect cancellation; **contract test** = `RemoteBackend` against in-process server with ScriptedEngine.
- **Fallback tests**: primary returns `Unavailable` → degraded lookup, recovery after health check.
- **LLM smoke (nightly/manual, non-blocking)**: tiny model (e.g. ~0.6B Q4), temp 0, fixed seed; assert only structure: valid JSON, output script matches target language, non-empty. Never assert exact text.
- **Quality eval** (`offlinegloss eval`): ~50 sentences/words per pair → report (Markdown) for comparing models/prompts; informational, not pass/fail.

## Over-engineering flags (deliberately NOT doing)
No plugin system; no built-in TLS or user accounts; no OpenAPI codegen initially; no mDNS in MVP; no custom binary dictionary format (SQLite); no MT engine; no history sync; no separate `api` crate (types in `core::api`); no tap-a-word segmentation.

## Verification of this plan
Each milestone's "done when" is the acceptance test; M0 spike reports gate M1/M4 technology choices (especially `llama-cpp-2` on Android and Slint IME/intents) before significant code is written.
