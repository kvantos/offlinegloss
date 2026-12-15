//! Hidden developer commands (cargo feature `dev-fixtures`).

use clap::{Args, Subcommand};
use offlinegloss_core::test_util;

use super::Ctx;
use crate::output::{CliResult, exit};

#[derive(Debug, Args)]
pub struct DevArgs {
    #[command(subcommand)]
    cmd: DevCmd,
}

#[derive(Debug, Subcommand)]
enum DevCmd {
    /// Install the small built-in test dictionaries (zh-en, ru-en, en)
    InstallFixtures,
}

pub fn run(ctx: &Ctx, args: &DevArgs) -> CliResult {
    match args.cmd {
        DevCmd::InstallFixtures => {
            test_util::install_all_fixtures(&ctx.paths)?;
            crate::errln!(
                "Installed test dictionaries into {}",
                ctx.paths.data_dir().display()
            );
            Ok(exit::OK)
        }
    }
}
