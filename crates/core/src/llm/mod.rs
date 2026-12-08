//! Local AI translation and word explanation (specs/002-local-llm): engine trait, prompts,
//! grammar, parsing, chunking, memory check, model catalog and registry, evaluation.
//! No llama.cpp or HTTP dependency here (constitution II).

pub mod catalog;
pub mod eval;
pub mod explain;
pub mod gguf;
pub mod grammar;
pub mod install;
pub mod memory;
pub mod prompt;
pub mod registry;
pub mod service;
pub mod translate;
