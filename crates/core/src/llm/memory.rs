//! Memory estimate and check before loading a model (FR-008, data-model.md §4, research
//! R4).

use serde::Serialize;

use super::catalog::ModelCatalog;
use super::gguf::ModelMeta;
use super::registry::{InstalledModel, ModelOrigin};

const MIB: u64 = 1 << 20;

/// Memory a model needs at context `n_ctx`: the catalog's measured `mem_required` for
/// catalog models, otherwise `file + KV cache + max(0.7 × file, 512 MiB)`.
pub fn estimate(model: &InstalledModel, catalog: Option<&ModelCatalog>, n_ctx: u32) -> u64 {
    if model.origin == ModelOrigin::Catalog {
        if let Some(c) = catalog.and_then(|c| c.get(&model.id)) {
            if c.version == model.version {
                return c.mem_required;
            }
        }
    }
    estimate_file(model.file_size, &model.meta, n_ctx)
}

/// The conservative formula for a GGUF of `file_size` bytes.
pub fn estimate_file(file_size: u64, meta: &ModelMeta, n_ctx: u32) -> u64 {
    let compute = ((file_size as f64) * 0.7) as u64;
    file_size + meta.kv_bytes(n_ctx) + compute.max(512 * MIB)
}

/// Outcome of the check (data-model.md §4 thresholds).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Fit {
    /// need ≤ 85 % of available: load.
    Ok,
    /// 85–100 % of available: warn, load (ask on a terminal).
    Warn,
    /// need > available: refuse unless forced.
    Refuse,
}

pub fn check(need: u64, available: u64) -> Fit {
    if need as f64 <= 0.85 * available as f64 {
        Fit::Ok
    } else if need <= available {
        Fit::Warn
    } else {
        Fit::Refuse
    }
}
