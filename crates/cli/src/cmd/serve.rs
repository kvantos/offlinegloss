//! `offlinegloss serve` (specs/003-home-server contracts/cli.md `serve`; research R7, R14).

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use clap::Args;
use offlinegloss_core::api::BackendInfo;
use offlinegloss_core::backend::Backend;
use offlinegloss_core::settings::{self, ServerEngine};
use offlinegloss_server::{
    Auth, RequestLog, Server, ServerConfig, ServerError, WorkerConfig, token,
};

use super::Ctx;
use crate::output::{CliError, CliResult, exit};

#[derive(Debug, Args)]
pub struct ServeArgs {
    /// Address and port to listen on, repeatable (default: server.listen, 127.0.0.1:7737)
    #[arg(long, value_name = "ADDR:PORT")]
    pub listen: Vec<String>,
    /// What generates: this machine's models or Ollama (default: server.engine, local)
    #[arg(long, value_name = "local|ollama")]
    pub engine: Option<ServerEngine>,
    /// Ollama's address (default: server.ollama_url, http://127.0.0.1:11434)
    #[arg(long, value_name = "URL")]
    pub ollama_url: Option<String>,
    /// Ollama model for explanations, and translations unless --ollama-translate-model
    /// (default: server.ollama_model)
    #[arg(long, value_name = "NAME")]
    pub ollama_model: Option<String>,
    /// Ollama model for translations (default: server.ollama_translate_model, else
    /// --ollama-model)
    #[arg(long, value_name = "NAME")]
    pub ollama_translate_model: Option<String>,
    /// Seconds a translation or explanation waits for the model before "busy"
    /// (default: server.queue_wait_secs)
    #[arg(long, value_name = "SECS")]
    pub queue_wait: Option<u64>,
    /// Accept requests without a token (only when listening on 127.0.0.1 or [::1])
    #[arg(long)]
    pub no_auth: bool,
    /// Do not log requests
    #[arg(long)]
    pub quiet: bool,
}

/// The settings with the engine flags applied (they override `server.*`).
fn engine_settings(ctx: &Ctx, args: &ServeArgs) -> Result<settings::Settings, CliError> {
    let mut all = ctx.settings.clone();
    let s = &mut all.server;
    if let Some(e) = args.engine {
        s.engine = e;
    }
    let ollama_flags = args.ollama_url.is_some()
        || args.ollama_model.is_some()
        || args.ollama_translate_model.is_some();
    if ollama_flags && s.engine != ServerEngine::Ollama {
        return Err(CliError::Usage(
            "--ollama-url, --ollama-model and --ollama-translate-model need --engine ollama".into(),
        ));
    }
    if let Some(u) = &args.ollama_url {
        settings::check_http_url("--ollama-url", u)
            .map_err(|e| CliError::Usage(e.to_string().replace("invalid configuration: ", "")))?;
        s.ollama_url = u.clone();
    }
    if let Some(m) = &args.ollama_model {
        s.ollama_model = Some(m.clone());
    }
    if let Some(m) = &args.ollama_translate_model {
        s.ollama_translate_model = Some(m.clone());
    }
    Ok(all)
}

pub fn run(ctx: &Ctx, args: &ServeArgs) -> CliResult {
    let all = engine_settings(ctx, args)?;
    all.write.validate()?;
    let s = &all.server;
    let listen = settings::parse_listen(if args.listen.is_empty() {
        &s.listen
    } else {
        &args.listen
    })
    .map_err(|e| CliError::Usage(e.to_string().replace("invalid configuration: ", "")))?;
    let queue_wait = args.queue_wait.unwrap_or(s.queue_wait_secs);
    settings::check_queue_wait(queue_wait).map_err(|e| CliError::Usage(e.to_string()))?;
    let auth = if args.no_auth {
        token::check_no_auth(&listen).map_err(CliError::Usage)?;
        Auth::None
    } else {
        let t = token::load_or_create(&ctx.paths).map_err(|e| CliError::Data(e.to_string()))?;
        Auth::Token(t.into())
    };

    let catalog = offlinegloss_remote::catalog_fetch::local_model_catalog(&ctx.paths).catalog;
    let (backend, warnings): (Arc<dyn Backend>, _) =
        offlinegloss_server::backend(ctx.paths.clone(), all.clone(), catalog)
            .map_err(CliError::Usage)?;
    let info = backend.info()?;
    let config = ServerConfig {
        listen,
        auth: auth.clone(),
        worker: WorkerConfig {
            queue_wait: Duration::from_secs(queue_wait),
            ..WorkerConfig::default()
        },
        log: if args.quiet {
            RequestLog::Quiet
        } else {
            RequestLog::Stderr
        },
        write: all.write.clone(),
    };

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| CliError::Data(format!("cannot start the server runtime: {e}")))?;
    rt.block_on(async {
        let server = Server::bind(config, backend, ctx.paths.clone())
            .await
            .map_err(|e| match e {
                ServerError::NoAuth(m) => CliError::Usage(m),
                ServerError::Bind { .. } => CliError::Data(e.to_string()),
            })?;
        print_banner(&server.local_addrs(), &info, &warnings, &auth);
        server.run(offlinegloss_server::stop_signal()).await;
        crate::errln!("Server stopped.");
        Ok(exit::OK)
    })
}

/// The startup lines (contracts/cli.md `serve`), on stderr.
fn print_banner(addrs: &[SocketAddr], info: &BackendInfo, warnings: &[String], auth: &Auth) {
    crate::errln!(
        "OfflineGloss server {}, API v{}",
        env!("CARGO_PKG_VERSION"),
        offlinegloss_core::api::API_VERSION
    );
    for a in addrs {
        let hint = if a.ip().is_loopback() {
            format!(
                " (this machine only; use --listen 0.0.0.0:{} for the home network)",
                a.port()
            )
        } else if a.ip().is_unspecified() {
            " (all networks; from other devices use this machine's network address)".into()
        } else {
            String::new()
        };
        crate::errln!("Listening on http://{a}{hint}");
    }
    crate::errln!("{}", engine_line(info));
    for w in warnings {
        crate::errln!("warning: {w}");
    }
    if info.models.is_empty() {
        crate::errln!(
            "note: no model installed; translate and explain will answer \"model_needed\""
        );
    }
    let dicts: Vec<&str> = info.dictionaries.iter().map(|d| d.id.as_str()).collect();
    if dicts.is_empty() {
        crate::errln!("Dictionaries: none (see `offlinegloss dict --help`)");
    } else {
        crate::errln!("Dictionaries: {}", dicts.join(", "));
    }
    match auth {
        Auth::Token(_) => crate::errln!("Token: run `offlinegloss server token` to show it"),
        Auth::None => crate::errln!("Token: none (--no-auth; requests from this machine only)"),
    }
    if let Some(a) = addrs.first() {
        crate::errln!("MCP: http://{a}/mcp");
    }
}

/// `Engine: local · translation: … · explanations: … · zh: …`; Ollama with its URL.
fn engine_line(info: &BackendInfo) -> String {
    let mut parts = vec![match &info.engine.url {
        Some(u) => format!("Engine: {} ({u})", info.engine.kind),
        None => format!("Engine: {}", info.engine.kind),
    }];
    let with_role = |role: &str| {
        info.models
            .iter()
            .filter(|m| m.roles.iter().any(|r| r == role))
            .map(|m| m.id.as_str())
            .collect::<Vec<_>>()
    };
    for (role, label) in [("translate", "translation"), ("explain", "explanations")] {
        let ids = with_role(role);
        if !ids.is_empty() {
            parts.push(format!("{label}: {}", ids.join(", ")));
        }
    }
    let mut langs: Vec<&str> = info
        .models
        .iter()
        .flat_map(|m| m.roles.iter())
        .filter_map(|r| r.strip_prefix("lang:"))
        .collect();
    langs.sort_unstable();
    langs.dedup();
    for l in langs {
        parts.push(format!(
            "{l}: {}",
            with_role(&format!("lang:{l}")).join(", ")
        ));
    }
    parts.join(" · ")
}
