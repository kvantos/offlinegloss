# OfflineGloss Constitution

## Core Principles

### I. Privacy & Offline First

- All features MUST work without network access, except the explicitly network-bound
  ones: downloading models/dictionaries and using a user-configured OfflineGloss server.
- User text (queries, translations, history) MUST NOT leave the device unless the user
  has configured a server, and then only to that server.
- No telemetry, analytics, crash reporting or third-party network calls, ever.
- Models and dictionaries are NEVER bundled in app packages; they are downloaded or
  imported by the user, with integrity verification (sha256) for catalog downloads.

Rationale: privacy is the product's reason to exist.

### II. UI-Independent Core

- `offlinegloss-core` MUST NOT depend on any UI toolkit, HTTP framework/client or C/C++
  inference library. It holds domain types, dictionaries, prompts, storage, settings,
  the `Backend` and `LlmEngine` traits, and the server API wire types.
- Every user-facing capability MUST be reachable from the `offlinegloss` CLI before (or
  at the same time as) it appears in the GUI.
- Prompts and output parsing exist in exactly one place (core); the server and local mode
  reuse them.
- Platform-specific code (JNI, Android lifecycle, Metal) is confined to small, named
  modules in the crate that needs it.

Rationale: testability, reuse by server/CLI/GUI, and cheap builds of the core everywhere.

### III. Graceful Degradation & Low-Memory Respect

- Dictionary lookup MUST work with no model loaded and no server reachable.
- Dictionary-only mode never translates sentences; it MUST say so clearly instead of
  failing silently.
- Model loading MUST be lazy, show progress, and be cancellable; models MUST be releasable
  on low-memory signals or idle timeout.
- Before loading a model the app MUST check available RAM and warn or refuse.
- When the selected backend is unavailable, the app MUST fall back to dictionary-only and
  show a visible status indicator; it recovers automatically when the backend returns.
- Any long-running operation (generation, download, load) MUST be cancellable.

Rationale: target devices include 6–8 GB phones and weak machines.

### IV. Stable, Documented Server Contract

- The HTTP API is versioned by path (`/v1`). Within a major version only additive,
  backward-compatible changes are allowed.
- Every endpoint MUST be documented in `docs/api.md` with request/response examples that
  are exercised by tests.
- Non-streaming responses are first-class; streaming (SSE) is optional for clients.
- Errors use stable machine-readable codes.
- Auth is a bearer token; unauthenticated access is only allowed on loopback.

Rationale: third-party clients (e.g. KOReader plugin, legacy Android UI) must be possible
without coordination.

### V. Deterministic Testing

- Core logic (normalization, dictionary import/lookup, storage, prompt rendering, output
  parsing, fallback) MUST have unit tests; new behavior lands with its tests.
- Tests in CI MUST NOT depend on a real LLM or network. LLM behavior is tested via
  scripted engines, recorded model outputs (fixtures) and prompt snapshots.
- Real-model checks are allowed only as non-blocking smoke/eval jobs that assert structure
  (valid JSON, target-language script), never exact text.
- Server and remote client MUST share a contract test against an in-process server.

Rationale: LLM output is non-deterministic; the code around it must not be.

### VI. Simplicity for a Single Maintainer

- Prefer the simplest design that satisfies the current spec (YAGNI). Any added crate,
  service, protocol or abstraction layer MUST be justified in the feature's plan
  (Complexity Tracking).
- Explicitly out of scope unless the constitution is amended: plugin systems, built-in
  TLS, user accounts, history sync, machine-translation engines or runtimes other than
  the local LLM engine (e.g. CTranslate2, ONNX, Marian), custom binary storage formats
  (SQLite is used instead).
- Translation-only models (e.g. MADLAD-400) are allowed when they run through the same
  local inference engine as the LLMs (llama.cpp via `llama-cpp-2`, GGUF files); they MUST
  NOT add a second inference engine or runtime. Word explanations still require a general
  LLM.
- Dependencies are chosen for maintenance health and cross-platform buildability
  (pure Rust or vendored-from-source builds; rustls, not OpenSSL).

Rationale: the project must stay maintainable by one person.

## Technology & Platform Constraints

- Language: Rust stable; Cargo workspace (`core`, `llama`, `remote`, `server`, `cli`, `gui`).
- GUI: Slint only (no WebView, no Java/Kotlin UI). Android may use a minimal Gradle/manifest
  wrapper and JNI calls, but no Java UI code.
- Local inference: llama.cpp via `llama-cpp-2`, GGUF models, behind a cargo feature.
- Async: tokio. Server: axum. HTTP client: reqwest + rustls. Storage: SQLite (rusqlite,
  bundled). Config: TOML.
- Platforms: Linux (Wayland first), macOS Apple Silicon, Android API 26+ (arm64-v8a).
- Languages: zh, en, ru (any direction).
- License: MIT for code. Dictionary data keeps its own license (e.g. CC BY-SA) with
  attribution shown in the app; data is hosted separately from code.

## Development Workflow & Quality Gates

- Work follows Spec Kit: `/speckit-specify` → (`/speckit-clarify`) → `/speckit-plan` →
  `/speckit-tasks` → (`/speckit-analyze`) → `/speckit-implement`. One feature = one
  `specs/NNN-name/` directory and one git branch.
- Specs describe WHAT and WHY (user-visible behavior, acceptance scenarios); technology
  choices belong in plan.md.
- A feature is mergeable only when: `cargo fmt --check`, `cargo clippy -D warnings` and
  `cargo test` pass in CI for the affected crates; its acceptance scenarios are verified;
  docs (`docs/api.md`, README) are updated if behavior changed.
- Risky technology assumptions are validated by a spike (recorded in
  `specs/NNN-name/research.md`) before dependent features are planned.

## Governance

- This constitution supersedes other practices. Every `plan.md` MUST contain a
  Constitution Check; violations are allowed only when recorded and justified in
  Complexity Tracking.
- Amendments: edit this file via `/speckit-constitution`, with a Sync Impact Report and a
  semantic version bump (MAJOR: principle removed/redefined; MINOR: principle/section
  added or materially expanded; PATCH: wording).
- The original architecture plan lives in `docs/architecture.md` as background; where it
  conflicts with this constitution or a ratified spec, the constitution/spec wins.

**Version**: 1.1.0 | **Ratified**: 2026-12-06 | **Last Amended**: 2026-12-10
