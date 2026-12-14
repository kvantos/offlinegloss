//! `offlinegloss server token` (specs/003-home-server contracts/cli.md; research R6).

use clap::{Args, Subcommand};
use offlinegloss_server::token;

use super::Ctx;
use crate::output::{CliError, CliResult, exit};

#[derive(Debug, Args)]
pub struct ServerArgs {
    #[command(subcommand)]
    pub command: ServerCommand,
}

#[derive(Debug, Subcommand)]
pub enum ServerCommand {
    /// Print the access token of this machine's server (created if there is none)
    Token(TokenArgs),
}

#[derive(Debug, Args)]
pub struct TokenArgs {
    /// Replace the token with a new one (running servers need a restart)
    #[arg(long)]
    pub new: bool,
}

pub fn run(ctx: &Ctx, args: &ServerArgs) -> CliResult {
    match &args.command {
        ServerCommand::Token(a) => run_token(ctx, a),
    }
}

fn run_token(ctx: &Ctx, args: &TokenArgs) -> CliResult {
    let t = if args.new {
        token::create_new(&ctx.paths)
    } else {
        token::load_or_create(&ctx.paths)
    }
    .map_err(|e| CliError::Data(e.to_string()))?;
    if ctx.out.json {
        ctx.out.print_json(&serde_json::json!({ "token": t }));
    } else {
        crate::outln!("{t}");
    }
    if args.new {
        eprintln!("Restart running servers to use the new token.");
    }
    Ok(exit::OK)
}
