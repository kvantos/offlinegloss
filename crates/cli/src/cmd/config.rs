//! `config get|set` for the known settings keys (data-model.md §3).

use std::path::PathBuf;

use clap::{Args, Subcommand};
use offlinegloss_core::dict::catalog::is_allowed_url;
use offlinegloss_core::paths;
use offlinegloss_core::settings::{ColorMode, Settings};
use serde_json::json;

use super::Ctx;
use crate::output::{CliError, CliResult, exit};

const KEYS: &str = "history.enabled, catalog_url, output.color, data_dir, model.active, \
model.catalog_url, model.idle_unload_secs, model.threads, model.context, translate.target, \
explain.lang";

#[derive(Debug, Args)]
pub struct ConfigArgs {
    #[command(subcommand)]
    cmd: ConfigCmd,
}

#[derive(Debug, Subcommand)]
enum ConfigCmd {
    /// Print the effective value of a setting
    Get { key: String },
    /// Change a setting (an empty value resets catalog_url, data_dir, model.active and
    /// model.catalog_url to the default)
    Set { key: String, value: String },
}

fn unknown(key: &str) -> CliError {
    CliError::Usage(format!("unknown setting '{key}' (known: {KEYS})"))
}

fn color_name(c: ColorMode) -> &'static str {
    match c {
        ColorMode::Auto => "auto",
        ColorMode::Always => "always",
        ColorMode::Never => "never",
    }
}

/// Effective value: configured, overridden (data dir), or default.
fn get(ctx: &Ctx, s: &Settings, key: &str) -> CliResult<serde_json::Value> {
    Ok(match key {
        "history.enabled" => json!(s.history.enabled),
        "catalog_url" => json!(s.catalog_url()),
        "output.color" => json!(color_name(s.output.color)),
        "data_dir" => json!(ctx.paths.data_dir()),
        "model.active" => json!(s.model.active),
        "model.catalog_url" => json!(s.model.catalog_url()),
        "model.idle_unload_secs" => json!(s.model.idle_unload_secs),
        "model.threads" => json!(s.model.threads),
        "model.context" => json!(s.model.context),
        "translate.target" => json!(s.translate.target),
        "explain.lang" => json!(s.explain.lang),
        _ => return Err(unknown(key)),
    })
}

fn set(s: &mut Settings, key: &str, value: &str) -> CliResult<()> {
    let invalid = |m: &str| CliError::Usage(format!("invalid value for {key}: {m}"));
    match key {
        "history.enabled" => {
            s.history.enabled = match value {
                "true" | "on" | "yes" => true,
                "false" | "off" | "no" => false,
                _ => return Err(invalid("expected true or false")),
            }
        }
        "catalog_url" if value.is_empty() => s.catalog_url = None,
        "catalog_url" => {
            if !is_allowed_url(value) {
                return Err(invalid(
                    "must be an https:// URL (http:// only for localhost)",
                ));
            }
            s.catalog_url = Some(value.to_owned());
        }
        "output.color" => {
            s.output.color = match value {
                "auto" => ColorMode::Auto,
                "always" => ColorMode::Always,
                "never" => ColorMode::Never,
                _ => return Err(invalid("expected auto, always or never")),
            }
        }
        "data_dir" if value.is_empty() => s.data_dir = None,
        "data_dir" => {
            let p = PathBuf::from(value);
            if !p.is_absolute() {
                return Err(invalid("must be an absolute path"));
            }
            s.data_dir = Some(p);
        }
        "model.active" if value.is_empty() => s.model.active = None,
        "model.active" => s.model.active = Some(value.to_owned()),
        "model.catalog_url" if value.is_empty() => s.model.catalog_url = None,
        "model.catalog_url" => {
            if !is_allowed_url(value) {
                return Err(invalid(
                    "must be an https:// URL (http:// only for localhost)",
                ));
            }
            s.model.catalog_url = Some(value.to_owned());
        }
        "model.idle_unload_secs" => {
            s.model.idle_unload_secs = value
                .parse()
                .map_err(|_| invalid("expected a number of seconds"))?
        }
        "model.threads" => {
            s.model.threads = value
                .parse()
                .map_err(|_| invalid("expected a number (0 = physical cores)"))?
        }
        "model.context" => {
            s.model.context = value
                .parse()
                .map_err(|_| invalid("expected a number of tokens (0 = default)"))?
        }
        "translate.target" => {
            s.translate.target = value.parse().map_err(|e: String| invalid(&e))?
        }
        "explain.lang" => s.explain.lang = value.parse().map_err(|e: String| invalid(&e))?,
        _ => return Err(unknown(key)),
    }
    Ok(())
}

pub fn run(ctx: &Ctx, args: &ConfigArgs) -> CliResult {
    match &args.cmd {
        ConfigCmd::Get { key } => {
            let v = get(ctx, &ctx.settings, key)?;
            if ctx.out.json {
                ctx.out.print_json(&json!({ "key": key, "value": v }));
            } else {
                crate::outln!(
                    "{}",
                    v.as_str().map_or_else(|| v.to_string(), str::to_owned)
                );
            }
        }
        ConfigCmd::Set { key, value } => {
            let file = paths::config_file()?;
            // Re-read so concurrent edits by hand are not lost between load and save.
            let mut s = Settings::load(&file)?;
            set(&mut s, key, value.trim())?;
            s.save(&file)?;
            if ctx.out.json {
                let v = if key == "data_dir" {
                    json!(s.data_dir)
                } else {
                    get(ctx, &s, key)?
                };
                ctx.out.print_json(&json!({ "key": key, "value": v }));
            } else {
                crate::outln!("Set {key} in {}.", file.display());
            }
        }
    }
    Ok(exit::OK)
}
