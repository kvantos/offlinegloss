//! `model` commands (specs/002-local-llm contracts/cli.md `model`).

use std::io::IsTerminal;

use clap::{Args, Subcommand};
use offlinegloss_core::CoreError;
use offlinegloss_core::cancel::CancelFlag;
use offlinegloss_core::lang::Lang;
use offlinegloss_core::llm::ModelKind;
use offlinegloss_core::llm::catalog::{
    self, CatalogModel, CatalogStatus, ModelCatalog, SpeedClass, SpeedHere,
};
use offlinegloss_core::llm::install::install_from_part;
use offlinegloss_core::llm::memory;
use offlinegloss_core::llm::registry::{self, ImportOptions, InstalledModel, ModelStatus, UseFor};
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
        /// Do not ask before downloading a model that is slow on this machine
        #[arg(long)]
        yes: bool,
    },
    /// List installed models
    List,
    /// Choose the model for translations and/or explanations, or for one language
    Use {
        #[arg(required_unless_present = "clear")]
        id: Option<String>,
        /// Role: a general model defaults to both, a translation-only model to translate
        #[arg(long = "for", value_enum, value_name = "ROLE", conflicts_with = "lang")]
        role: Option<RoleArg>,
        /// Use the model for this language (texts and words in it)
        #[arg(long, value_parser = parse_lang, value_name = "zh|en|ru")]
        lang: Option<Lang>,
        /// With --lang: remove the language rule
        #[arg(long, requires = "lang", conflicts_with = "id")]
        clear: bool,
    },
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
        ModelCmd::Install { ids, yes } => runtime()?.block_on(install(ctx, ids, *yes)),
        ModelCmd::List => list(ctx),
        ModelCmd::Use {
            id,
            lang: Some(lang),
            clear,
            ..
        } => use_for_lang(ctx, *lang, if *clear { None } else { id.as_deref() }),
        ModelCmd::Use { id, role, .. } => use_model(
            ctx,
            id.as_deref().expect("clap requires an id without --clear"),
            role.map(RoleArg::to_use_for),
        ),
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

/// Status of an installed catalog model that the catalog no longer lists (007 spec edge case).
const NO_LONGER_OFFERED: &str = "no longer offered";

/// `fast (~8.1 words/s)`, `(est.)` for estimates, `–` without a figure.
fn speed_text(s: Option<&SpeedHere>) -> String {
    s.map_or_else(
        || "–".to_owned(),
        |s| {
            let words = if s.words_per_s >= 10.0 {
                format!("{:.0}", s.words_per_s)
            } else {
                format!("{:.1}", s.words_per_s)
            };
            let est = if s.estimated { " (est.)" } else { "" };
            format!("{} (~{words} words/s){est}", s.class.as_str())
        },
    )
}

fn kind_text(k: ModelKind) -> &'static str {
    match k {
        ModelKind::General => "general",
        ModelKind::Translation => "translate",
    }
}

/// Installed catalog models that the catalog no longer lists.
fn not_offered<'a>(
    installed: &'a [InstalledModel],
    catalog: &ModelCatalog,
) -> Vec<&'a InstalledModel> {
    installed
        .iter()
        .filter(|m| m.origin == registry::ModelOrigin::Catalog && catalog.get(&m.id).is_none())
        .collect()
}

async fn show_catalog(ctx: &Ctx, refresh: bool) -> CliResult {
    let fetched = get_catalog(ctx, refresh).await?;
    let installed = registry::list(&ctx.db()?)?;
    let class = DeviceClass::current();
    let machine = sysmem::machine_class();
    let total = sysmem::total_memory();
    let catalog = &fetched.catalog;
    let star = catalog.recommended(class, total).map(|m| m.id.as_str());

    struct Row<'a> {
        m: &'a CatalogModel,
        status: CatalogStatus,
        suitable: bool,
        recommended: bool,
        speed: Option<SpeedHere>,
    }
    let mut rows: Vec<Row> = catalog
        .models
        .iter()
        .map(|m| Row {
            m,
            status: catalog::status(m, &installed, &ctx.paths),
            suitable: m.suitable(class, total),
            recommended: star == Some(m.id.as_str()),
            speed: m.speed_here(machine),
        })
        .collect();
    // General models by tier, then translation models; catalog order within (stable sort).
    rows.sort_by_key(|r| (!r.m.kind.is_general(), r.m.tier()));
    let gone = not_offered(&installed, catalog);

    if ctx.out.json {
        let mut items: Vec<Value> = rows
            .iter()
            .map(|r| {
                let m = r.m;
                json!({
                    "id": m.id, "name": m.name, "version": m.version,
                    "kind": m.kind, "prompt_format": m.prompt_format,
                    "file_size": m.file_size, "mem_required": m.mem_required,
                    "tier": m.tier(), "suitable": r.suitable, "speed": r.speed,
                    "langs": m.langs, "recommended_for": m.recommended_for,
                    "recommended": r.recommended, "default": m.default, "license": m.license,
                    "attribution": m.attribution, "source_url": m.source_url,
                    "note": m.note, "status": r.status,
                })
            })
            .collect();
        items.extend(gone.iter().map(|m| {
            json!({
                "id": m.id, "name": m.name, "version": m.version,
                "kind": m.meta.kind, "prompt_format": m.meta.prompt_format,
                "file_size": m.file_size, "status": "no_longer_offered",
            })
        }));
        ctx.out.print_json(&json!({
            "source": fetched.source,
            "offline": fetched.offline,
            "device_class": class,
            "machine_class": machine,
            "models": items,
        }));
        return Ok(exit::OK);
    }
    let mark = |r: &Row| {
        if r.recommended {
            "★ "
        } else if r.suitable {
            "· "
        } else {
            "  "
        }
    };
    let mut table: Vec<[String; 9]> = rows
        .iter()
        .map(|r| {
            [
                format!("{}{}", mark(r), r.m.id),
                r.m.name.clone(),
                kind_text(r.m.kind).to_owned(),
                human_bytes(r.m.file_size),
                human_bytes(r.m.mem_required),
                r.m.tier().label().to_owned(),
                speed_text(r.speed.as_ref()),
                r.m.license.clone(),
                status_text(r.status).to_owned(),
            ]
        })
        .collect();
    table.extend(gone.iter().map(|m| {
        [
            format!("  {}", m.id),
            m.name.clone(),
            kind_text(m.meta.kind).to_owned(),
            human_bytes(m.file_size),
            "–".into(),
            "–".into(),
            "–".into(),
            "–".into(),
            NO_LONGER_OFFERED.into(),
        ]
    }));
    print_table(
        ctx,
        [
            "  ID",
            "NAME",
            "KIND",
            "SIZE",
            "MEMORY",
            "TIER",
            "SPEED HERE",
            "LICENSE",
            "STATUS",
        ],
        &table,
    );
    if fetched.offline {
        eprintln!("Offline: showing the {} model catalog.", fetched.source);
    }
    if star.is_none() {
        if let Some(m) = catalog.smallest_general(class) {
            eprintln!(
                "note: no catalog model fits this machine's memory well; the smallest is {}",
                m.id
            );
        }
    }
    if !rows.iter().any(|r| r.status == CatalogStatus::Installed) {
        if let Some(id) = star {
            eprintln!("Install the recommended model with: offlinegloss model install {id}");
        }
    }
    Ok(exit::OK)
}

/// FR-006, FR-020: the slow-note and the catalog note before a download; `false` when the
/// user declines on a terminal.
fn before_download(ctx: &Ctx, item: &CatalogModel, yes: bool) -> bool {
    if let Some(s) = item.speed_here(sysmem::machine_class()) {
        if s.class == SpeedClass::Slow {
            eprintln!(
                "note: {} is slow on this machine (about {:.1} words per second; {} download).",
                item.id,
                s.words_per_s,
                human_bytes(item.file_size)
            );
            let tty = std::io::stdin().is_terminal() && std::io::stderr().is_terminal();
            if tty && !yes && !ctx.out.json && !confirm("Continue?") {
                return false;
            }
        }
    }
    if let Some(note) = &item.note {
        eprintln!("note: {note}");
    }
    true
}

async fn install(ctx: &Ctx, ids: &[String], yes: bool) -> CliResult {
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
        if !before_download(ctx, item, yes) {
            eprintln!("{id} was not downloaded.");
            return Ok(exit::CANCELLED);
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
                    if out.became_translation {
                        eprintln!("{id} is now the translation model.");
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
    memory::estimate(m, Some(catalog), context_len(ctx, m))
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
                    "kind": m.meta.kind, "prompt_format": m.meta.prompt_format,
                    "roles": roles(m, &ctx.settings),
                    "offered": m.origin != registry::ModelOrigin::Catalog
                        || catalog.get(&m.id).is_some(),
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
    let table: Vec<[String; 8]> = rows
        .iter()
        .map(|(m, st, need, _)| {
            [
                m.id.clone(),
                m.name.clone(),
                kind_text(m.meta.kind).to_owned(),
                human_bytes(m.file_size),
                human_bytes(*need),
                m.origin.as_str().to_owned(),
                if m.origin == registry::ModelOrigin::Catalog && catalog.get(&m.id).is_none() {
                    format!("{} ({NO_LONGER_OFFERED})", st.as_str().replace('_', " "))
                } else {
                    st.as_str().replace('_', " ")
                },
                role_text(m, &ctx.settings),
            ]
        })
        .collect();
    print_table(
        ctx,
        [
            "ID", "NAME", "KIND", "SIZE", "MEMORY", "ORIGIN", "STATUS", "ROLE",
        ],
        &table,
    );
    if active.is_none() && rows.iter().any(|(m, ..)| m.meta.kind.is_general()) {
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

#[derive(Debug, Clone, Copy, clap::ValueEnum)]
enum RoleArg {
    Translate,
    Explain,
    Both,
}

impl RoleArg {
    fn to_use_for(self) -> UseFor {
        match self {
            RoleArg::Translate => UseFor::Translate,
            RoleArg::Explain => UseFor::Explain,
            RoleArg::Both => UseFor::Both,
        }
    }
}

/// `model use [--for]` (specs/007-model-choices contracts/cli.md `model use`).
fn use_model(ctx: &Ctx, id: &str, role: Option<UseFor>) -> CliResult {
    let config = engine::config_file()?;
    let (m, role) = registry::use_model_for(&ctx.db()?, &ctx.paths, &config, id, role)?;
    let note = catalog_fetch::local_model_catalog(&ctx.paths)
        .catalog
        .get(id)
        .and_then(|c| c.note.clone());
    if ctx.out.json {
        let s = offlinegloss_core::settings::Settings::load(&config)?;
        ctx.out.print_json(&json!({
            "id": m.id, "for": role, "active": s.model.active, "translate_model": s.translate.model,
        }));
    } else {
        if matches!(role, UseFor::Translate | UseFor::Both) {
            crate::outln!("Translation model: {} ({}).", m.id, m.name);
        }
        if matches!(role, UseFor::Explain | UseFor::Both) {
            crate::outln!("Explanation model: {} ({}).", m.id, m.name);
        }
    }
    if let Some(n) = note {
        eprintln!("note: {n}");
    }
    Ok(exit::OK)
}

fn parse_lang(s: &str) -> Result<Lang, String> {
    s.parse()
}

/// `model use --lang <lang> [<id> | --clear]` (contracts/cli.md `model use`, FR-017).
fn use_for_lang(ctx: &Ctx, lang: Lang, id: Option<&str>) -> CliResult {
    let config = engine::config_file()?;
    let db = ctx.db()?;
    let m = registry::set_language_rule(&db, &ctx.paths, &config, lang, id)?;
    if ctx.out.json {
        ctx.out
            .print_json(&json!({"lang": lang, "model": m.as_ref().map(|m| &m.id)}));
        return Ok(exit::OK);
    }
    match m {
        None => crate::outln!("Rule for {lang} removed."),
        Some(m) => {
            crate::outln!("Model for {lang}: {} ({}).", m.id, m.name);
            if !m.meta.kind.is_general() {
                let s = offlinegloss_core::settings::Settings::load(&config)?;
                if let Some(active) = registry::active(&db, &s)? {
                    eprintln!(
                        "note: explanations of {lang} words keep using '{}'",
                        active.id
                    );
                }
            }
        }
    }
    Ok(exit::OK)
}

/// A model's roles (contracts/cli.md `model list`): `explain`, `translate`, `lang:<l>`.
fn roles(m: &InstalledModel, settings: &offlinegloss_core::settings::Settings) -> Vec<String> {
    let mut r = Vec::new();
    if settings.model.active.as_deref() == Some(m.id.as_str()) {
        r.push("explain");
    }
    // With no translation model, the general model also translates (data-model.md §3).
    let translates = match settings.translate.model.as_deref() {
        Some(t) => t == m.id,
        None => settings.model.active.as_deref() == Some(m.id.as_str()),
    };
    if translates {
        r.push("translate");
    }
    let mut r: Vec<String> = r.into_iter().map(String::from).collect();
    for (l, id) in &settings.model.by_language {
        if *id == m.id {
            r.push(format!("lang:{l}"));
        }
    }
    r
}

/// ROLE column text: `explain+translate`, `zh`, …
fn role_text(m: &InstalledModel, settings: &offlinegloss_core::settings::Settings) -> String {
    roles(m, settings)
        .iter()
        .map(|r| r.strip_prefix("lang:").unwrap_or(r))
        .collect::<Vec<_>>()
        .join("+")
}

fn import(ctx: &Ctx, file: &std::path::Path, opts: &ImportOptions) -> CliResult {
    let db = ctx.db()?;
    let out = registry::import(&db, &engine::config_file()?, file, opts)?;
    let m = &out.model;
    let catalog = catalog_fetch::local_model_catalog(&ctx.paths).catalog;
    let need = mem_needed(ctx, m, &catalog);
    let only = if m.meta.kind.is_general() {
        ""
    } else {
        "translation-only, "
    };
    if ctx.out.json {
        ctx.out.print_json(&json!({
            "id": m.id, "name": m.name, "origin": m.origin, "path": m.path,
            "kind": m.meta.kind, "file_size": m.file_size, "mem_required": need,
            "active": out.became_active, "translate": out.became_translation,
        }));
    } else {
        crate::outln!(
            "Imported {} ({only}{}, {}, needs about {} of memory).",
            m.id,
            m.name,
            human_bytes(m.file_size),
            human_bytes(need)
        );
        if out.became_active {
            crate::outln!("{} is now the active model.", m.id);
        }
        if out.became_translation {
            crate::outln!("{} is now the translation model.", m.id);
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
    let removed = registry::remove(&db, &ctx.paths, &engine::config_file()?, id)?;
    if ctx.out.json {
        ctx.out
            .print_json(&json!({ "removed": id, "rules_removed": removed.rules }));
    } else {
        crate::outln!("Removed {id}.");
        for l in &removed.rules {
            crate::outln!("Rule for {l} removed.");
        }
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
    let lang_tag = installed
        .as_ref()
        .map(|m| m.meta.prompt_format)
        .or(item.map(|c| c.prompt_format))
        == Some(offlinegloss_core::llm::PromptFormat::LangTag);
    let n_ctx = match &installed {
        Some(m) => context_len(ctx, m),
        None if lang_tag => offlinegloss_core::llm::translate::SEQ2SEQ_CONTEXT,
        None => match ctx.settings.model.context {
            0 => DeviceClass::current().default_context(),
            n => n,
        },
    };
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
