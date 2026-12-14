//! OfflineGloss home server (feature 003): the HTTP API v1 and the MCP tools over one
//! [`offlinegloss_core::backend::Backend`], plus the Ollama engine.
//!
//! Prompts, dictionaries and output checks stay in `offlinegloss-core`; this crate only
//! carries requests to them (research R1).
