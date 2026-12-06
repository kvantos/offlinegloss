//! Subcommand implementations.

#[cfg(feature = "dev-fixtures")]
pub mod dev;
pub mod lookup;

use clap::Args;
use offlinegloss_core::paths::Paths;
use offlinegloss_core::settings::Settings;
use offlinegloss_core::userdata::db::UserDb;

use crate::output::{CliError, CliResult, Output};

/// Everything a command needs.
pub struct Ctx {
    pub out: Output,
    pub paths: Paths,
    #[expect(dead_code, reason = "read by history recording (US4, T060)")]
    pub settings: Settings,
    #[expect(dead_code, reason = "read by history recording (US4, T060)")]
    pub no_history: bool,
}

impl Ctx {
    pub fn db(&self) -> CliResult<UserDb> {
        Ok(UserDb::open(&self.paths.user_db())?)
    }
}

/// Placeholder for command groups planned in later user stories.
#[derive(Debug, Args)]
pub struct NotYet {
    #[arg(trailing_var_arg = true, allow_hyphen_values = true, hide = true)]
    args: Vec<String>,
}

pub fn not_yet(name: &str, story: &str) -> CliResult {
    Err(CliError::Usage(format!(
        "`{name}` is not implemented yet (planned in feature 001, {story})"
    )))
}
