//! Local inference for OfflineGloss: loads GGUF models with llama.cpp (`llama-cpp-2`) and
//! implements `offlinegloss_core::llm::LlmEngine` (specs/002-local-llm research R1, R7, R10).
//!
//! Prompts, grammars and parsing live in `offlinegloss-core`; this crate only renders the
//! model's chat template and runs generation.

pub mod engine;
pub mod template;
