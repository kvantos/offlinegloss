//! `config get|set` for the known settings keys (data-model.md §3).

use std::path::PathBuf;

use clap::{Args, Subcommand};
use offlinegloss_core::dict::catalog::is_allowed_url;
use offlinegloss_core::lang::Lang;
use offlinegloss_core::llm::catalog::is_valid_model_id;
use offlinegloss_core::paths;
use offlinegloss_core::settings::{self, ColorMode, ServerSettings, Settings};
use offlinegloss_core::write::{Category, Profile};
use serde_json::json;

use super::Ctx;
use crate::output::{CliError, CliResult, exit};

const KEYS: &str = "history.enabled, catalog_url, output.color, data_dir, model.active, \
model.catalog_url, model.idle_unload_secs, model.threads, model.context, \
model.by_language.<zh|en|ru>, translate.target, translate.model, explain.lang, server.listen, \
server.engine, server.ollama_url, server.ollama_model, server.ollama_translate_model, \
server.queue_wait_secs, remote.url, remote.token, write.profile, write.audience, write.off, \
write.<email|document>.<sentence_words|hard_words|paragraph_sentences|paragraph_words|body_sentences|grade>";

#[derive(Debug, Args)]
pub struct ConfigArgs {
    #[command(subcommand)]
    cmd: ConfigCmd,
}

#[derive(Debug, Subcommand)]
enum ConfigCmd {
    /// Print the effective value of a setting
    Get {
        key: String,
        /// Print remote.token itself instead of "(set)"
        #[arg(long)]
        reveal: bool,
    },
    /// Change a setting (an empty value resets catalog_url, data_dir, model.active,
    /// model.catalog_url, translate.model and the server.*, remote.* and write.* keys to the
    /// default and removes a model.by_language rule; server.listen and write.off take
    /// comma-separated lists)
    Set { key: String, value: String },
}

fn unknown(key: &str) -> CliError {
    CliError::Usage(format!("unknown setting '{key}' (known: {KEYS})"))
}

/// `model.by_language.<lang>` → the language; another language is a usage error naming the key.
fn by_language_key(key: &str) -> Option<CliResult<Lang>> {
    let lang = key.strip_prefix("model.by_language.")?;
    Some(lang.parse().map_err(|_| {
        CliError::Usage(format!(
            "unknown setting '{key}': model.by_language takes zh, en or ru"
        ))
    }))
}

/// `write.<profile>.<limit>` → the profile and the limit's name.
fn limit_key(key: &str) -> Option<(Profile, &str)> {
    let (profile, limit) = key.strip_prefix("write.")?.split_once('.')?;
    Some((profile.parse().ok()?, limit))
}

fn model_id(key: &str, value: &str) -> CliResult<String> {
    if is_valid_model_id(value) {
        Ok(value.to_owned())
    } else {
        Err(CliError::Usage(format!(
            "invalid value for {key}: a model id (2–64 lowercase letters, digits, '.' or '-')"
        )))
    }
}

fn color_name(c: ColorMode) -> &'static str {
    match c {
        ColorMode::Auto => "auto",
        ColorMode::Always => "always",
        ColorMode::Never => "never",
    }
}

/// Effective value: configured, overridden (data dir), or default.
fn get(ctx: &Ctx, s: &Settings, key: &str, reveal: bool) -> CliResult<serde_json::Value> {
    if let Some(lang) = by_language_key(key) {
        return Ok(json!(s.model.by_language.get(&lang?)));
    }
    if let Some((profile, limit)) = limit_key(key) {
        let v = s.write.limits(profile).get(limit);
        return v.map(|v| json!(v)).ok_or_else(|| unknown(key));
    }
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
        "translate.model" => json!(s.translate.model),
        "explain.lang" => json!(s.explain.lang),
        "server.listen" => json!(s.server.listen.join(",")),
        "server.engine" => json!(s.server.engine.as_str()),
        "server.ollama_url" => json!(s.server.ollama_url),
        "server.ollama_model" => json!(s.server.ollama_model),
        "server.ollama_translate_model" => json!(s.server.ollama_translate_model),
        "server.queue_wait_secs" => json!(s.server.queue_wait_secs),
        "remote.url" => json!(s.remote.url),
        // A secret: shown only on request (contracts/cli.md `config`).
        "remote.token" if reveal => json!(s.remote.token),
        "remote.token" => json!(s.remote.token.as_ref().map(|_| "(set)")),
        "write.profile" => json!(s.write.profile.as_str()),
        "write.audience" => json!(s.write.audience.as_str()),
        "write.off" => {
            let names: Vec<&str> = s.write.off.iter().map(|c| c.as_str()).collect();
            json!(names.join(","))
        }
        _ => return Err(unknown(key)),
    })
}

/// A non-empty value, or `None` for an empty one (reset).
fn opt(value: &str) -> Option<String> {
    (!value.is_empty()).then(|| value.to_owned())
}

fn set(s: &mut Settings, key: &str, value: &str) -> CliResult<()> {
    let invalid = |m: &str| CliError::Usage(format!("invalid value for {key}: {m}"));
    if let Some(lang) = by_language_key(key) {
        let lang = lang?;
        if value.is_empty() {
            s.model.by_language.remove(&lang);
        } else {
            s.model.by_language.insert(lang, model_id(key, value)?);
        }
        return Ok(());
    }
    if let Some((profile, limit)) = limit_key(key) {
        let limits = match profile {
            Profile::Email => &mut s.write.email,
            Profile::Document => &mut s.write.document,
        };
        let slot = limits.get_mut(limit).ok_or_else(|| unknown(key))?;
        *slot = match value {
            "" => None,
            // Anything that is no number fails the range check, which names the range.
            v => Some(v.parse().unwrap_or(u32::MAX)),
        };
        return limits
            .validate(&format!("write.{}", profile.as_str()))
            .map_err(|e| CliError::Usage(e.to_string()));
    }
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
        "translate.model" if value.is_empty() => s.translate.model = None,
        "translate.model" => s.translate.model = Some(model_id(key, value)?),
        "explain.lang" => s.explain.lang = value.parse().map_err(|e: String| invalid(&e))?,
        "server.listen" if value.is_empty() => s.server.listen = ServerSettings::default().listen,
        "server.listen" => {
            let list: Vec<String> = value.split(',').map(|a| a.trim().to_owned()).collect();
            settings::parse_listen(&list).map_err(|e| invalid(&e.to_string()))?;
            s.server.listen = list;
        }
        "server.engine" => s.server.engine = value.parse().map_err(|e: String| invalid(&e))?,
        "server.ollama_url" if value.is_empty() => {
            s.server.ollama_url = settings::DEFAULT_OLLAMA_URL.to_owned()
        }
        "server.ollama_url" => {
            settings::check_http_url(key, value).map_err(|e| invalid(&e.to_string()))?;
            s.server.ollama_url = value.to_owned();
        }
        "server.ollama_model" => s.server.ollama_model = opt(value),
        "server.ollama_translate_model" => s.server.ollama_translate_model = opt(value),
        "server.queue_wait_secs" => {
            let secs = value
                .parse()
                .map_err(|_| invalid("expected a number of seconds"))?;
            settings::check_queue_wait(secs).map_err(|e| invalid(&e.to_string()))?;
            s.server.queue_wait_secs = secs;
        }
        "remote.url" if value.is_empty() => s.remote.url = None,
        "remote.url" => {
            settings::check_http_url(key, value).map_err(|e| invalid(&e.to_string()))?;
            s.remote.url = Some(value.trim_end_matches('/').to_owned());
        }
        "remote.token" => s.remote.token = opt(value),
        "write.profile" if value.is_empty() => s.write.profile = Default::default(),
        "write.profile" => s.write.profile = value.parse().map_err(|e: String| invalid(&e))?,
        "write.audience" if value.is_empty() => s.write.audience = Default::default(),
        "write.audience" => s.write.audience = value.parse().map_err(|e: String| invalid(&e))?,
        "write.off" => {
            let mut off = value
                .split(',')
                .filter(|c| !c.trim().is_empty())
                .map(str::parse)
                .collect::<Result<Vec<Category>, _>>()
                .map_err(|e| invalid(&e))?;
            off.sort();
            off.dedup();
            s.write.off = off;
        }
        _ => return Err(unknown(key)),
    }
    Ok(())
}

pub fn run(ctx: &Ctx, args: &ConfigArgs) -> CliResult {
    match &args.cmd {
        ConfigCmd::Get { key, reveal } => {
            let v = get(ctx, &ctx.settings, key, *reveal)?;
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
                    get(ctx, &s, key, false)?
                };
                ctx.out.print_json(&json!({ "key": key, "value": v }));
            } else {
                crate::outln!("Set {key} in {}.", file.display());
            }
        }
    }
    Ok(exit::OK)
}
