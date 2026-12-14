//! Local inference for OfflineGloss: loads GGUF models with llama.cpp (`llama-cpp-2`) and
//! implements `offlinegloss_core::llm::LlmEngine` (specs/002-local-llm research R1, R7, R10).
//!
//! Prompts, grammars and parsing live in `offlinegloss-core`; this crate only renders the
//! model's chat template and runs generation.

pub mod engine;
pub mod template;

use offlinegloss_core::backend::{EngineLoader, LoadSpec};
use offlinegloss_core::cancel::CancelFlag;
use offlinegloss_core::llm::{LlmEngine, LlmError};

/// Loads GGUF files with llama.cpp (specs/003-home-server research R2).
#[derive(Debug, Default, Clone, Copy)]
pub struct LlamaLoader;

impl EngineLoader for LlamaLoader {
    fn load(
        &self,
        spec: &LoadSpec,
        progress: &mut dyn FnMut(f32),
        cancel: &CancelFlag,
    ) -> Result<Box<dyn LlmEngine>, LlmError> {
        let opts = engine::LoadOptions {
            path: spec.path.clone(),
            model_id: spec.model_id.clone(),
            name: spec.name.clone(),
            n_ctx: spec.n_ctx,
            threads: spec.threads,
            prompt_format: spec.prompt_format,
        };
        Ok(Box::new(engine::LlamaEngine::load(opts, progress, cancel)?))
    }
}
