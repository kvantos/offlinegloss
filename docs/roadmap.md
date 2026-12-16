# OfflineGloss Roadmap (Spec-Driven Development)

Each feature goes through Spec Kit:
`/speckit-specify` → `/speckit-clarify` (optional) → `/speckit-plan` → `/speckit-tasks`
→ `/speckit-analyze` (optional) → `/speckit-implement`.
Each feature gets its own `specs/NNN-name/` directory and git branch `NNN-name`.
Background: [architecture.md](architecture.md). Rules: [constitution](../.specify/memory/constitution.md).

| # | Feature (spec dir) | Milestone in architecture.md | Depends on | Status |
|---|---|---|---|---|
| 001 | `001-dictionary-lookup` — workspace + core, curated dictionary install, StarDict import, normalized lookup (pinyin, inflected forms), history/favorites, CLI, CI | M1 (dictionary part) | — | Done (PR #1, 2026-12-07; dictionaries `dicts-20261207`) |
| 002 | `002-local-llm` — model catalog/download, local translate (streaming) + word explain (structured), cancel, RAM checks, eval command. research.md contains the llama.cpp spike (desktop + Android) and model choice | M0(a,c) + M1 (LLM part) | 001 | Implemented (PR #3, 2026-12-10; catalog `models-latest`); bilingual rating of the eval (T080) pending |
| 003 | `003-home-server` — `offlinegloss serve`, API v1 + docs, token auth, SSE, Ollama engine, remote client in CLI, fallback to dictionary-only; MCP tools for AI assistants (stdio and HTTP) | M2 | 001, 002 | Implemented (PR #5, 2026-12-15). GitHub Copilot as MCP host not checked yet (Claude Code was) |
| 004 | `004-desktop-gui` — Slint app on Linux/macOS: Translate, Dictionary, History, Settings, status indicator, model & dictionary manager; Writing tab (008) and Phrases tab (009) on the same core | M3 | 001–003 | Not started |
| 005 | `005-android-app` — Android build, share target, copy, lifecycle/memory handling. research.md contains the Slint-on-Android spike | M0(b) + M4 | 004 | Not started |
| 006 | `006-distribution` — release CI, AUR, Flatpak, .dmg, APK/F-Droid | M3–M5 packaging | 004, 005 | Not started |
| 007 | `007-model-choices` — larger general models for 8–16 GB desktops/Macs (size tiers, speed expectations, Gemma 4 E4B), dedicated translation-only models (MADLAD-400 3B) next to the general model, per-language model rules (e.g. Chinese → Qwen3.5 4B), catalog quality notes, eval comparison | M1 follow-up | 002 | Implemented (PR #4, 2026-12-14; catalog `models-latest` updated 2026-12-14). Apple Silicon speed figures are estimates (2× the laptop CPU) until measured after the first release (research R4) |
| 008 | `008-writing-assistant` — analyze and improve the user's own English text, in the spirit of readability editors: highlights for long/complex sentences, hard-to-read sentences, words with simpler alternatives, adverbs, passive voice, filler phrases, and grammar/clarity/style issues; writing intents (e.g. email, request, report) that check for missing parts (what is requested, by when) and tone for the audience (co-worker, manager, general). Suggests, never rewrites the whole text: every suggestion has a reason, and the user accepts one or edits the text themselves. Fixed rules for the highlights (instant, offline, deterministic); local LLM for intent, missing parts, tone and suggested wordings. Prompts and rules built from the maintainer's writing notes and IBCS ([design inputs](writing-assistant-inputs.md)). Core + CLI (`write check`); GUI tab in 004. English first, designed for ru/zh later | M1 follow-up | 002, 007 | Implemented (branch `008-writing-assistant`, 2026-12-16), also over the API and MCP. Two weeks of use on own emails (T069) pending |
| 009 | `009-phrase-finder` — find other ways to say something: synonyms, alternative phrasings of an idea, idioms, phrasal verbs and sayings on a subject, each with meaning, register and an example. Offline thesaurus data where a permissive source exists, local LLM for phrasings and idioms. Core + CLI (`phrase`); GUI tab in 004. English first | M1 follow-up | 002 (001 for dictionary data) | Not started |
| later | DSL import, LAN discovery (mDNS), partial-JSON streaming, Android GPU inference | M5 | — | Backlog |

Spikes are not separate features: each is the first task of the feature that depends on it and is
recorded in that feature's `research.md` with a go/no-go before the rest of the plan is fixed.
