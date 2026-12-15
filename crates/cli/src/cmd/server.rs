//! `offlinegloss server token` and `server check` (specs/003-home-server contracts/cli.md;
//! research R6, R10).

use clap::{Args, Subcommand};
use offlinegloss_core::api::{ErrorCode, ServerInfo};
use offlinegloss_remote::RemoteBackend;
use offlinegloss_remote::backend::{ClientError, TOKEN_HINT, client_wording};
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
    /// Check a server: reachable, token accepted, versions, engine, models, dictionaries
    Check(CheckArgs),
}

#[derive(Debug, Args)]
pub struct CheckArgs {
    /// The server (default: remote.url)
    #[arg(value_name = "URL")]
    pub url: Option<String>,
    /// The server's access token (default: remote.token)
    #[arg(long, value_name = "TOKEN", allow_hyphen_values = true)]
    pub token: Option<String>,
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
        ServerCommand::Check(a) => run_check(ctx, a),
    }
}

fn run_check(ctx: &Ctx, args: &CheckArgs) -> CliResult {
    let configured = ctx.settings.remote.url.as_deref().filter(|u| !u.is_empty());
    let url = args.url.as_deref().or(configured).ok_or_else(|| {
        CliError::Usage(
            "no server given: run `offlinegloss server check <URL>` or set one with \
             `offlinegloss config set remote.url http://<address>:7737`"
                .into(),
        )
    })?;
    // The configured token goes only to the configured server.
    let same = configured.is_some_and(|c| c.trim_end_matches('/') == url.trim_end_matches('/'));
    let token = args
        .token
        .clone()
        .or_else(|| same.then(|| ctx.settings.remote.token.clone()).flatten());
    let b =
        RemoteBackend::new(url, token.as_deref()).map_err(|e| CliError::Usage(e.to_string()))?;
    // Reachability first: `health` needs no token.
    b.health().map_err(|e| failure(&b, e))?;
    let info = b.server_info().map_err(|e| failure(&b, e))?;
    if ctx.out.json {
        let mut v = serde_json::to_value(&info).expect("info serializes");
        v["url"] = b.url().into();
        v["reachable"] = true.into();
        v["token_accepted"] = token.is_some().into();
        ctx.out.print_json(&v);
        return Ok(exit::OK);
    }
    print_check(&b, &info, token.is_some());
    Ok(exit::OK)
}

/// A failed check: unreachable exit 3, refused token exit 2 (contracts/cli.md).
fn failure(b: &RemoteBackend, e: ClientError) -> CliError {
    match e {
        ClientError::Unreachable(reason) => {
            CliError::Network(format!("server {} is unreachable: {reason}", b.url()))
        }
        ClientError::Api(a) if a.code == ErrorCode::Unauthorized => {
            CliError::Usage(TOKEN_HINT.into())
        }
        ClientError::Api(a) => {
            CliError::Llm(offlinegloss_core::llm::LlmError::Api(client_wording(a)))
        }
        ClientError::Protocol(m) => CliError::Network(format!(
            "server {} did not answer as an OfflineGloss server: {m}",
            b.url()
        )),
        ClientError::Cancelled => CliError::Core(offlinegloss_core::CoreError::Cancelled),
    }
}

fn print_check(b: &RemoteBackend, info: &ServerInfo, token: bool) {
    let i = &info.backend;
    let list = |v: Vec<String>| {
        if v.is_empty() {
            "none".to_owned()
        } else {
            v.join(", ")
        }
    };
    let models = i
        .models
        .iter()
        .map(|m| {
            let roles: Vec<&str> = m
                .roles
                .iter()
                .map(|r| r.strip_prefix("lang:").unwrap_or(r))
                .collect();
            if roles.is_empty() {
                m.id.clone()
            } else {
                format!("{} ({})", m.id, roles.join(", "))
            }
        })
        .collect();
    let engine = match &i.engine.url {
        Some(u) => format!("{} ({u})", i.engine.kind),
        None => i.engine.kind.clone(),
    };
    crate::outln!(
        "Server:       {} (OfflineGloss {}, API v{})",
        b.url(),
        info.server_version,
        info.api_version
    );
    crate::outln!(
        "Token:        {}",
        if token {
            "accepted"
        } else {
            "not needed (the server runs without a token)"
        }
    );
    crate::outln!("Engine:       {engine}");
    crate::outln!("Models:       {}", list(models));
    crate::outln!(
        "Dictionaries: {}",
        list(i.dictionaries.iter().map(|d| d.id.clone()).collect())
    );
    crate::outln!(
        "Operations:   {}",
        list(i.operations.iter().map(|o| o.as_str().to_owned()).collect())
    );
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
        crate::errln!("Restart running servers to use the new token.");
    }
    Ok(exit::OK)
}
