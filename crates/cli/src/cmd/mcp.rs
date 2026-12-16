//! `offlinegloss mcp`: the MCP tools on stdin/stdout for AI hosts such as Claude Code and
//! GitHub Copilot (specs/003-home-server contracts/cli.md `mcp`, mcp-tools.md).

use std::time::Duration;

use clap::Args;
use offlinegloss_server::WorkerConfig;

use super::Ctx;
use crate::engine::{self, EngineArgs, RemoteArgs};
use crate::output::{CliError, CliResult, exit};

#[derive(Debug, Args)]
pub struct McpArgs {
    #[command(flatten)]
    pub remote: RemoteArgs,
}

/// Serves until stdin closes, then exits 0. Whatever needs a model uses the same
/// backend as `translate` (this machine, or `remote.url` unless `--local`); lookups and the
/// rules of the writing check always run here. Messages go to stderr only.
pub fn run(ctx: &Ctx, args: &McpArgs) -> CliResult {
    ctx.settings.write.validate()?;
    let selected = engine::select_with(ctx, &EngineArgs::default(), &args.remote, || {
        let catalog = offlinegloss_remote::catalog_fetch::local_model_catalog(&ctx.paths).catalog;
        offlinegloss_server::local_backend(ctx.paths.clone(), ctx.settings.clone(), catalog)
    })?;
    if let Some(server) = selected.server() {
        crate::errln!("offlinegloss mcp: the language model runs on {server}");
    }
    let worker = WorkerConfig {
        queue_wait: Duration::from_secs(ctx.settings.server.queue_wait_secs),
        ..WorkerConfig::default()
    };
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| CliError::Data(format!("cannot start the MCP runtime: {e}")))?;
    rt.block_on(offlinegloss_server::mcp::serve_stdio(
        selected.into_shared(),
        ctx.paths.clone(),
        worker,
        ctx.settings.write.clone(),
    ))
    .map_err(|e| CliError::Data(format!("MCP: {e}")))?;
    Ok(exit::OK)
}
