# OfflineGloss Roadmap (Spec-Driven Development)

Each feature goes through Spec Kit:
`/speckit-specify` → `/speckit-clarify` (optional) → `/speckit-plan` → `/speckit-tasks`
→ `/speckit-analyze` (optional) → `/speckit-implement`.
Each feature gets its own `specs/NNN-name/` directory and git branch `NNN-name`.
Background: [architecture.md](architecture.md). Rules: [constitution](../.specify/memory/constitution.md).

| # | Feature (spec dir) | Milestone in architecture.md | Depends on | Status |
|---|---|---|---|---|
| 001 | `001-dictionary-lookup` — workspace + core, curated dictionary install, StarDict import, normalized lookup (pinyin, inflected forms), history/favorites, CLI, CI | M1 (dictionary part) | — | Done (PR #1, 2026-12-07; dictionaries `dicts-20261207`) |
| 002 | `002-local-llm` — model catalog/download, local translate (streaming) + word explain (structured), cancel, RAM checks, eval command. research.md contains the llama.cpp spike (desktop + Android) and model choice | M0(a,c) + M1 (LLM part) | 001 | Not started |
| 003 | `003-home-server` — `offlinegloss serve`, API v1 + docs, token auth, SSE, Ollama engine, remote client in CLI, fallback to dictionary-only | M2 | 001, 002 | Not started |
| 004 | `004-desktop-gui` — Slint app on Linux/macOS: Translate, Dictionary, History, Settings, status indicator, model & dictionary manager | M3 | 001–003 | Not started |
| 005 | `005-android-app` — Android build, share target, copy, lifecycle/memory handling. research.md contains the Slint-on-Android spike | M0(b) + M4 | 004 | Not started |
| 006 | `006-distribution` — release CI, AUR, Flatpak, .dmg, APK/F-Droid | M3–M5 packaging | 004, 005 | Not started |
| 007 | `007-model-choices` — larger general models for 8–32 GB desktops/Macs (size tiers, speed expectations), dedicated translation-only models (MADLAD-400 3B) next to the general model, eval comparison | M1 follow-up | 002 | Spec |
| later | DSL import, LAN discovery (mDNS), partial-JSON streaming, Android GPU inference | M5 | — | Backlog |

Spikes are not separate features: each is the first task of the feature that depends on it and is
recorded in that feature's `research.md` with a go/no-go before the rest of the plan is fixed.
