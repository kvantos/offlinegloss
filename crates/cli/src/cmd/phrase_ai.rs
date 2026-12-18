//! `phrase --ai`: the model part (specs/009-phrase-finder US3).

use offlinegloss_core::phrase::{PhraseQuery, PhraseResult};

use super::Ctx;
use super::phrase::PhraseArgs;
use crate::output::{CliError, CliResult};

pub fn run(_ctx: &Ctx, _args: &PhraseArgs, _q: &PhraseQuery, _offline: PhraseResult) -> CliResult {
    Err(CliError::Usage(
        "--ai is not available in this build yet".into(),
    ))
}
