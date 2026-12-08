//! `model` commands (specs/002-local-llm contracts/cli.md `model`).

use std::io::IsTerminal;

use clap::{Args, Subcommand};
use offlinegloss_core::CoreError;
use offlinegloss_core::cancel::CancelFlag;
use offlinegloss_core::llm::catalog::{self, CatalogModel, CatalogStatus, ModelCatalog};
use offlinegloss_core::llm::install::install_from_part;
use offlinegloss_core::llm::memory;
use offlinegloss_core::llm::registry::{self, ImportOptions, InstalledModel, ModelStatus};
use offlinegloss_core::sysmem::{self, DeviceClass};
use offlinegloss_remote::catalog_fetch::{self, FetchedModelCatalog};
use offlinegloss_remote::download::download;
use serde_json::{Value, json};

use super::dict::{ProgressReporter, human_bytes};
use super::{Ctx, confirm, print_table};
use crate::engine::{self, context_len};
use crate::output::{CliError, CliResult, exit};

#[derive(Debug, Args)]
pub struct ModelArgs {
    #[command(subcommand)]
    cmd: ModelCmd,
}

#[derive(Debug, Subcommand)]
enum ModelCmd {
    /// List models available for download (★ = recommended for this device)
    Catalog {
        /// Fetch the published catalog (otherwise the built-in or cached one is used)
        #[arg(long)]
        refresh: bool,
    },
    /// Download, verify and install models (interrupted downloads resume)
    Install {
        #[arg(required = true, value_name = "ID")]
        ids: Vec<String>,
    },
    /// List installed models
    List,
    /// Make an installed model the active one
    Use { id: String },
    /// Use a GGUF model file you already have (desktop only; the file is not copied)
    Import {
        file: std::path::PathBuf,
        /// Id to register it under (default: file-<file name>)
        #[arg(long)]
        id: Option<String>,
        /// Display name (default: the model's own name, else the file name)
        #[arg(long)]
        name: Option<String>,
        /// Replace an imported model with the same id
        #[arg(long)]
        replace: bool,
    },
    /// Uninstall a model (imported files are only unregistered, never deleted)
    Remove {
        id: String,
        /// Do not ask for confirmation
        #[arg(long)]
        yes: bool,
    },
    /// Show a model's details and its memory estimate on this device
    Info { id: String },
}

pub fn run(ctx: &Ctx, args: &ModelArgs) -> CliResult {
    match &args.cmd {
        ModelCmd::Catalog { refresh } => runtime()?.block_on(show_catalog(ctx, *refresh)),
        ModelCmd::Install { ids } => runtime()?.block_on(install(ctx, ids)),
        ModelCmd::List => list(ctx),
        ModelCmd::Use { id } => use_model(ctx, id),
        ModelCmd::Import {
            file,
            id,
            name,
            replace,
        } => import(
            ctx,
            file,
            &ImportOptions {
                id: id.clone(),
                name: name.clone(),
                replace: *replace,
            },
        ),
        ModelCmd::Remove { id, yes } => remove(ctx, id, *yes),
        ModelCmd::Info { id } => info(ctx, id),
    }
}

fn runtime() -> CliResult<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| CliError::Usage(format!("cannot start async runtime: {e}")))
}

async fn get_catalog(ctx: &Ctx, refresh: bool) -> CliResult<FetchedModelCatalog> {
    if !refresh {
        return Ok(catalog_fetch::local_model_catalog(&ctx.paths));
    }
    let client = offlinegloss_remote::client()?;
    Ok(
        catalog_fetch::fetch_model_catalog(&client, ctx.settings.model.catalog_url(), &ctx.paths)
            .await?,
    )
}

fn status_text(s: CatalogStatus) -> &'static str {
    match s {
        CatalogStatus::NotInstalled => "not installed",
        CatalogStatus::Partial => "partially downloaded",
        CatalogStatus::Installed => "installed",
        CatalogStatus::UpdateAvailable => "update available",
    }
}

fn join<T: std::fmt::Display>(v: &[T]) -> String {
    v.iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

fn classes(v: &[DeviceClass]) -> String {
    v.iter().map(|c| c.as_str()).collect::<Vec<_>>().join(",")
}

async fn show_catalog(ctx: &Ctx, refresh: bool) -> CliResult {
    let fetched = get_catalog(ctx, refresh).await?;
    let installed = registry::list(&ctx.db()?)?;
    let class = DeviceClass::current();
    let total = sysmem::total_memory();
    let rows: Vec<(&CatalogModel, CatalogStatus, bool)> = fetched
        .catalog
        .models
        .iter()
        .map(|m| {
            (
                m,
                catalog::status(m, &installed, &ctx.paths),
                m.is_recommended(class, total),
            )
        })
        .collect();

    if ctx.out.json {
        let items: Vec<Value> = rows
            .iter()
            .map(|(m, s, rec)| {
                json!({
                    "id": m.id, "name": m.name, "version": m.version,
                    "file_size": m.file_size, "mem_required": m.mem_required,
                    "langs": m.langs, "recommended_for": m.recommended_for,
                    "recommended": rec, "default": m.default, "license": m.license,
                    "attribution": m.attribution, "source_url": m.source_url, "status": s,
                })
            })
            .collect();
        ctx.out.print_json(&json!({
            "source": fetched.source,
            "offline": fetched.offline,
            "device_class": class,
            "models": items,
        }));
        return Ok(exit::OK);
    }
    let table: Vec<[String; 8]> = rows
        .iter()
        .map(|(m, s, rec)| {
            [
                format!("{}{}", if *rec { "★ " } else { "  " }, m.id),
                m.name.clone(),
                human_bytes(m.file_size),
                human_bytes(m.mem_required),
                join(&m.langs),
                classes(&m.recommended_for),
                m.license.clone(),
                status_text(*s).to_owned(),
            ]
        })
        .collect();
    print_table(
        ctx,
        [
            "  ID", "NAME", "SIZE", "MEMORY", "LANGS", "FOR", "LICENSE", "STATUS",
        ],
        &table,
    );
    if fetched.offline {
        eprintln!("Offline: showing the {} model catalog.", fetched.source);
    }
    if !rows.iter().any(|(_, s, _)| *s == CatalogStatus::Installed) {
        let pick = rows
            .iter()
            .find(|(m, _, rec)| *rec && m.default)
            .or(rows.iter().find(|r| r.2));
        if let Some((m, _, _)) = pick {
            eprintln!(
                "Install the recommended model with: offlinegloss model install {}",
                m.id
            );
        }
    }
    Ok(exit::OK)
}

async fn install(ctx: &Ctx, ids: &[String]) -> CliResult {
    let fetched = catalog_fetch::local_model_catalog(&ctx.paths);
    let db = ctx.db()?;
    let config = engine::config_file()?;
    let cancel = CancelFlag::new();
    {
        let cancel = cancel.clone();
        tokio::spawn(async move {
            if tokio::signal::ctrl_c().await.is_ok() {
                cancel.cancel();
            }
        });
    }
    let client = offlinegloss_remote::client()?;
    let mut done = Vec::new();
    let mut up_to_date = Vec::new();
    let mut failed: Vec<(String, CliError)> = Vec::new();
    for id in ids {
        let Some(item) = fetched.catalog.get(id) else {
            failed.push((
                id.clone(),
                CliError::Core(CoreError::NotFound(format!(
                    "model '{id}' is not in the catalog (see `offlinegloss model catalog`)"
                ))),
            ));
            continue;
        };
        let installed = registry::list(&db)?;
        if catalog::status(item, &installed, &ctx.paths) == CatalogStatus::Installed {
            if !ctx.out.json {
                eprintln!("{id} {} is already installed.", item.version);
            }
            up_to_date.push(json!({"id": id, "version": item.version}));
            continue;
        }
        let part = item.part_path(&ctx.paths);
        let mut reporter = ProgressReporter::new(ctx, &item.id, &item.version, item.file_size);
        let result = download(&client, &item.url, &part, |p| reporter.update(p), &cancel).await;
        reporter.finish();
        let result = match result {
            Ok(_) => {
                if !ctx.out.json {
                    eprintln!("Verifying {id}…");
                }
                install_from_part(&db, &ctx.paths, &config, item, &part, &cancel)
                    .map_err(CliError::from)
            }
            Err(e) => Err(CliError::from(e)),
        };
        match result {
            Ok(out) => {
                if !ctx.out.json {
                    eprintln!("Installed {id} {}.", item.version);
                    if out.became_active {
                        eprintln!("{id} is now the active model.");
                    }
                }
                done.push(json!({"id": id, "version": item.version, "active": out.became_active}));
            }
            Err(e) => {
                let cancelled = e.code() == "cancelled";
                failed.push((id.clone(), e));
                if cancelled {
                    break;
                }
            }
        }
    }
    let code = failed.first().map_or(exit::OK, |(_, e)| e.exit_code());
    if ctx.out.json {
        let failed_json: Vec<Value> = failed
            .iter()
            .map(|(id, e)| json!({"id": id, "error": {"code": e.code(), "message": e.message()}}))
            .collect();
        ctx.out.print_json(&json!({
            "installed": done, "up_to_date": up_to_date, "failed": failed_json,
        }));
    } else {
        for (id, e) in &failed {
            if e.code() == "cancelled" {
                eprintln!("Cancelled. Run the same command again to resume the download of {id}.");
            } else {
                ctx.out
                    .error(&CliError::Usage(format!("{id}: {}", e.message())));
            }
        }
    }
    Ok(code)
}

/// Memory needed by an installed model at this device's context length.
pub fn mem_needed(ctx: &Ctx, m: &InstalledModel, catalog: &ModelCatalog) -> u64 {
    memory::estimate(m, Some(catalog), context_len(ctx))
}

fn list(ctx: &Ctx) -> CliResult {
    let db = ctx.db()?;
    let models = registry::list(&db)?;
    let catalog = catalog_fetch::local_model_catalog(&ctx.paths).catalog;
    let active = registry::active(&db, &ctx.settings)?.map(|m| m.id);
    let rows: Vec<(InstalledModel, ModelStatus, u64, bool)> = models
        .into_iter()
        .map(|m| {
            let st = registry::status(&m, &ctx.paths, Some(&catalog));
            let need = mem_needed(ctx, &m, &catalog);
            let is_active = active.as_deref() == Some(m.id.as_str());
            (m, st, need, is_active)
        })
        .collect();
    if ctx.out.json {
        let items: Vec<Value> = rows
            .iter()
            .map(|(m, st, need, act)| {
                json!({
                    "id": m.id, "name": m.name, "version": m.version, "origin": m.origin,
                    "path": m.file_path(&ctx.paths), "file_size": m.file_size,
                    "mem_required": need, "status": st.as_str(), "active": act,
                })
            })
            .collect();
        ctx.out.print_json(&items);
        return Ok(exit::OK);
    }
    if rows.is_empty() {
        eprintln!(
            "No models are installed. {}.",
            capitalize(engine::INSTALL_HINT)
        );
        return Ok(exit::OK);
    }
    let table: Vec<[String; 7]> = rows
        .iter()
        .map(|(m, st, need, act)| {
            [
                m.id.clone(),
                m.name.clone(),
                human_bytes(m.file_size),
                human_bytes(*need),
                m.origin.as_str().to_owned(),
                st.as_str().replace('_', " "),
                if *act { "*".into() } else { String::new() },
            ]
        })
        .collect();
    print_table(
        ctx,
        ["ID", "NAME", "SIZE", "MEMORY", "ORIGIN", "STATUS", "ACTIVE"],
        &table,
    );
    if active.is_none() {
        eprintln!("No model is active: choose one with `offlinegloss model use <ID>`.");
    }
    for (m, st, _, _) in &rows {
        if let ModelStatus::Broken(reason) = st {
            eprintln!("{}: {reason}", m.id);
        }
    }
    Ok(exit::OK)
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| {
        f.to_uppercase().collect::<String>() + c.as_str()
    })
}

fn use_model(ctx: &Ctx, id: &str) -> CliResult {
    let m = registry::use_model(&ctx.db()?, &ctx.paths, &engine::config_file()?, id)?;
    if ctx.out.json {
        ctx.out.print_json(&json!({"active": m.id}));
    } else {
        crate::outln!("Active model: {} ({}).", m.id, m.name);
    }
    Ok(exit::OK)
}

fn import(ctx: &Ctx, file: &std::path::Path, opts: &ImportOptions) -> CliResult {
    let db = ctx.db()?;
    let out = registry::import(&db, &engine::config_file()?, file, opts)?;
    let m = &out.model;
    let catalog = catalog_fetch::local_model_catalog(&ctx.paths).catalog;
    let need = mem_needed(ctx, m, &catalog);
    if ctx.out.json {
        ctx.out.print_json(&json!({
            "id": m.id, "name": m.name, "origin": m.origin, "path": m.path,
            "file_size": m.file_size, "mem_required": need, "active": out.became_active,
        }));
    } else {
        crate::outln!(
            "Imported {} ({}, {}, needs about {} of memory).",
            m.id,
            m.name,
            human_bytes(m.file_size),
            human_bytes(need)
        );
        if out.became_active {
            crate::outln!("{} is now the active model.", m.id);
        }
    }
    Ok(exit::OK)
}

fn remove(ctx: &Ctx, id: &str, yes: bool) -> CliResult {
    let db = ctx.db()?;
    let m = registry::get(&db, id)?.ok_or_else(|| {
        CliError::Core(CoreError::NotFound(format!(
            "model '{id}' is not installed (see `offlinegloss model list`)"
        )))
    })?;
    if !yes {
        if !std::io::stdin().is_terminal() {
            return Err(CliError::Usage(format!(
                "refusing to remove '{id}' without confirmation; pass --yes"
            )));
        }
        let what = match m.origin {
            registry::ModelOrigin::Catalog => {
                format!("and delete its file ({})", human_bytes(m.file_size))
            }
            registry::ModelOrigin::File => "(the file itself is kept)".to_owned(),
        };
        if !confirm(&format!("Remove model '{id}' {what}?")) {
            eprintln!("Not removed.");
            return Ok(exit::OK);
        }
    }
    registry::remove(&db, &ctx.paths, &engine::config_file()?, id)?;
    if ctx.out.json {
        ctx.out.print_json(&json!({ "removed": id }));
    } else {
        crate::outln!("Removed {id}.");
    }
    Ok(exit::OK)
}

fn info(ctx: &Ctx, id: &str) -> CliResult {
    let db = ctx.db()?;
    let catalog = catalog_fetch::local_model_catalog(&ctx.paths).catalog;
    let installed = registry::get(&db, id)?;
    let item = catalog.get(id);
    if installed.is_none() && item.is_none() {
        return Err(CliError::Core(CoreError::NotFound(format!(
            "model '{id}' is neither installed nor in the catalog"
        ))));
    }
    let n_ctx = context_len(ctx);
    let available = sysmem::available_memory();
    let need = match (&installed, item) {
        (Some(m), _) => mem_needed(ctx, m, &catalog),
        (None, Some(c)) => c.mem_required,
        (None, None) => unreachable!(),
    };
    let fit = memory::check(need, available);
    let active = registry::active(&db, &ctx.settings)?.is_some_and(|m| m.id == id);
    let status = match &installed {
        Some(m) => registry::status(m, &ctx.paths, Some(&catalog)),
        None => ModelStatus::Broken(String::new()),
    };
    let status_str = if installed.is_some() {
        status.as_str().to_owned()
    } else {
        "not_installed".to_owned()
    };
    if ctx.out.json {
        ctx.out.print_json(&json!({
            "id": id,
            "installed": installed,
            "catalog": item,
            "status": status_str,
            "active": active,
            "device_class": DeviceClass::current(),
            "context": n_ctx,
            "mem_required": need,
            "available_memory": available,
            "fit": fit,
        }));
        return Ok(exit::OK);
    }
    let mut rows: Vec<(&str, String)> = vec![("ID", id.to_owned())];
    if let Some(m) = &installed {
        rows.extend([
            ("Name", m.name.clone()),
            ("Origin", m.origin.as_str().to_owned()),
            ("Version", m.version.clone()),
            ("Path", m.file_path(&ctx.paths).display().to_string()),
            ("Size", human_bytes(m.file_size)),
            ("Architecture", m.meta.arch.clone()),
            (
                "Layers",
                format!("{} ({} with KV cache)", m.meta.n_layer, m.meta.n_layer_kv),
            ),
            ("Trained context", m.meta.n_ctx_train.to_string()),
            ("Installed", m.installed_at.clone()),
        ]);
    }
    if let Some(c) = item {
        if installed.is_none() {
            rows.extend([
                ("Name", c.name.clone()),
                ("Version", c.version.clone()),
                ("Size", human_bytes(c.file_size)),
            ]);
        }
        rows.extend([
            ("Languages", join(&c.langs)),
            ("Recommended for", classes(&c.recommended_for)),
            ("License", c.license.clone()),
            ("Attribution", c.attribution.clone()),
            ("Source", c.source_url.clone()),
        ]);
    }
    rows.extend([
        ("Status", status_str.replace('_', " ")),
        ("Active", if active { "yes" } else { "no" }.to_owned()),
        (
            "Memory needed",
            format!("about {} at context {n_ctx}", human_bytes(need)),
        ),
        (
            "Memory available",
            format!(
                "{} ({})",
                human_bytes(available),
                match fit {
                    memory::Fit::Ok => "fits",
                    memory::Fit::Warn => "tight: loading warns",
                    memory::Fit::Refuse => "not enough: loading is refused",
                }
            ),
        ),
    ]);
    if let ModelStatus::Broken(reason) = &status {
        if installed.is_some() {
            rows.push(("Problem", reason.clone()));
        }
    }
    let width = rows.iter().map(|(k, _)| k.len()).max().unwrap_or(0);
    for (k, v) in rows {
        crate::outln!("{k:<width$}  {v}");
    }
    Ok(exit::OK)
}
