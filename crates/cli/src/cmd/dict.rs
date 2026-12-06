//! `dict` commands (contracts/cli.md "Dictionaries").

use std::io::{BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use clap::{Args, Subcommand};
use indicatif::{ProgressBar, ProgressStyle};
use offlinegloss_core::cancel::CancelFlag;
use offlinegloss_core::dict::catalog::{self, CatalogItem, ItemStatus};
use offlinegloss_core::dict::install::install_from_part;
use offlinegloss_core::dict::registry::{self, InstalledDict};
use offlinegloss_core::dict::stardict::{self, Ifo, ImportOptions};
use offlinegloss_remote::catalog_fetch::{self, FetchedCatalog};
use offlinegloss_remote::download::{Progress, download};
use serde_json::{Value, json};

use super::Ctx;
use crate::output::{CliError, CliResult, exit};

/// A cached catalog younger than this is used by `dict catalog` without --refresh.
const CATALOG_MAX_AGE: Duration = Duration::from_secs(24 * 3600);

#[derive(Debug, Args)]
pub struct DictArgs {
    #[command(subcommand)]
    cmd: DictCmd,
}

#[derive(Debug, Subcommand)]
enum DictCmd {
    /// List dictionaries available for download
    Catalog {
        /// Fetch the catalog even if a recent copy is cached
        #[arg(long)]
        refresh: bool,
    },
    /// Download, verify and install dictionaries (interrupted downloads resume)
    Install {
        #[arg(required = true, value_name = "ID")]
        ids: Vec<String>,
    },
    /// Update installed catalog dictionaries (all if no ID is given)
    Update {
        #[arg(value_name = "ID")]
        ids: Vec<String>,
    },
    /// List installed dictionaries in lookup order
    List,
    /// Show details, license and attribution of an installed dictionary
    Info { id: String },
    /// Include a dictionary in lookups
    Enable { id: String },
    /// Exclude a dictionary from lookups
    Disable { id: String },
    /// Change a dictionary's position in the lookup order (0 = first)
    Move {
        id: String,
        #[arg(long, value_name = "POSITION")]
        to: usize,
    },
    /// Import a StarDict dictionary (.ifo + .idx + .dict[.dz], optional .syn)
    Import {
        /// Path of the .ifo file
        #[arg(value_name = "PATH.ifo")]
        path: PathBuf,
        /// Dictionary id (default: derived from the dictionary name)
        #[arg(long)]
        id: Option<String>,
        /// Replace an installed dictionary with the same id without asking
        #[arg(long)]
        replace: bool,
    },
    /// Uninstall a dictionary and delete its data
    Remove {
        id: String,
        /// Do not ask for confirmation
        #[arg(long)]
        yes: bool,
    },
}

pub fn run(ctx: &Ctx, args: &DictArgs) -> CliResult {
    match &args.cmd {
        DictCmd::Catalog { refresh } => with_runtime(|| show_catalog(ctx, *refresh)),
        DictCmd::Install { ids } => with_runtime(|| install(ctx, ids, false)),
        DictCmd::Update { ids } => with_runtime(|| install(ctx, ids, true)),
        DictCmd::List => list(ctx),
        DictCmd::Info { id } => info(ctx, id),
        DictCmd::Enable { id } => set_enabled(ctx, id, true),
        DictCmd::Disable { id } => set_enabled(ctx, id, false),
        DictCmd::Move { id, to } => {
            registry::move_to(&ctx.db()?, id, *to)?;
            report_one(ctx, id, &format!("Moved {id} to position {to}."))
        }
        DictCmd::Import { path, id, replace } => import(ctx, path, id.clone(), *replace),
        DictCmd::Remove { id, yes } => remove(ctx, id, *yes),
    }
}

/// Runs `f` inside a multi-threaded tokio runtime (needed for network I/O
/// and Ctrl-C handling).
fn with_runtime<F>(f: impl FnOnce() -> F) -> CliResult
where
    F: Future<Output = CliResult>,
{
    with_runtime_value(f)
}

fn with_runtime_value<T, F>(f: impl FnOnce() -> F) -> CliResult<T>
where
    F: Future<Output = CliResult<T>>,
{
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| CliError::Usage(format!("cannot start async runtime: {e}")))?;
    rt.block_on(f())
}

// ---------------------------------------------------------------- catalog

async fn get_catalog(ctx: &Ctx, prefer_cache: bool) -> CliResult<FetchedCatalog> {
    let url = ctx.settings.catalog_url();
    if prefer_cache {
        if let Some(c) =
            catalog::load_cache(&ctx.paths).filter(|c| c.is_fresh(url, CATALOG_MAX_AGE))
        {
            return Ok(FetchedCatalog {
                catalog: c.catalog,
                fetched_at: c.fetched_at,
                offline: false,
            });
        }
    }
    let client = offlinegloss_remote::client()?;
    Ok(catalog_fetch::fetch_catalog(&client, url, &ctx.paths).await?)
}

async fn show_catalog(ctx: &Ctx, refresh: bool) -> CliResult {
    let fetched = get_catalog(ctx, !refresh).await?;
    let installed = registry::list(&ctx.db()?, &ctx.paths)?.dictionaries;
    let rows: Vec<(&CatalogItem, ItemStatus)> = fetched
        .catalog
        .dictionaries
        .iter()
        .map(|i| (i, catalog::status(i, &installed, &ctx.paths)))
        .collect();

    if ctx.out.json {
        let items: Vec<Value> = rows
            .iter()
            .map(|(i, s)| {
                json!({
                    "id": i.id, "name": i.name, "version": i.version,
                    "source_langs": i.source_langs, "target_langs": i.target_langs,
                    "entries": i.entries, "download_size": i.download_size,
                    "installed_size": i.installed_size, "license": i.license,
                    "status": s,
                })
            })
            .collect();
        ctx.out.print_json(&json!({
            "offline": fetched.offline,
            "fetched_at": fetched.fetched_at,
            "dictionaries": items,
        }));
        return Ok(exit::OK);
    }

    let table: Vec<[String; 6]> = rows
        .iter()
        .map(|(i, s)| {
            [
                i.id.clone(),
                i.name.clone(),
                langs(&i.source_langs, &i.target_langs),
                human_bytes(i.download_size),
                i.license.clone(),
                status_text(*s).to_owned(),
            ]
        })
        .collect();
    print_table(
        ctx,
        ["ID", "NAME", "LANGS", "SIZE", "LICENSE", "STATUS"],
        &table,
    );
    if fetched.offline {
        eprintln!(
            "Offline: showing the catalog cached at {}.",
            fetched.fetched_at
        );
    }
    Ok(exit::OK)
}

fn status_text(s: ItemStatus) -> &'static str {
    match s {
        ItemStatus::NotInstalled => "not installed",
        ItemStatus::Partial => "partially downloaded",
        ItemStatus::Installed => "installed",
        ItemStatus::UpdateAvailable => "update available",
    }
}

fn langs<T: std::fmt::Display>(src: &[T], tgt: &[T]) -> String {
    let j = |v: &[T]| {
        v.iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(",")
    };
    format!("{}→{}", j(src), j(tgt))
}

// ---------------------------------------------------------------- install / update

async fn install(ctx: &Ctx, ids: &[String], update: bool) -> CliResult {
    let fetched = get_catalog(ctx, false).await?;
    if fetched.offline && !ctx.out.json {
        eprintln!(
            "Offline: using the catalog cached at {}.",
            fetched.fetched_at
        );
    }
    let db = ctx.db()?;
    let installed = registry::list(&db, &ctx.paths)?.dictionaries;

    let targets: Vec<String> = if update && ids.is_empty() {
        installed
            .iter()
            .filter(|d| d.origin == "catalog")
            .map(|d| d.id.clone())
            .collect()
    } else {
        ids.to_vec()
    };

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

    for id in &targets {
        let Some(item) = fetched.catalog.get(id) else {
            let msg = if update && installed.iter().any(|d| &d.id == id) {
                format!("dictionary '{id}' is no longer in the catalog")
            } else {
                format!("dictionary '{id}' is not in the catalog (see `offlinegloss dict catalog`)")
            };
            failed.push((
                id.clone(),
                CliError::Core(offlinegloss_core::CoreError::NotFound(msg)),
            ));
            continue;
        };
        match catalog::status(item, &installed, &ctx.paths) {
            ItemStatus::Installed => {
                if !ctx.out.json {
                    eprintln!("{id} {} is already installed.", item.version);
                }
                up_to_date.push(json!({"id": id, "version": item.version}));
                continue;
            }
            ItemStatus::NotInstalled | ItemStatus::Partial if update => {
                failed.push((
                    id.clone(),
                    CliError::Core(offlinegloss_core::CoreError::NotFound(format!(
                        "dictionary '{id}' is not installed (use `dict install`)"
                    ))),
                ));
                continue;
            }
            _ => {}
        }
        match install_one(ctx, &db, &client, item, &cancel).await {
            Ok(entries) => {
                if !ctx.out.json {
                    eprintln!("Installed {id} {} ({entries} entries).", item.version);
                }
                done.push(json!({"id": id, "version": item.version}));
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
            "installed": done,
            "up_to_date": up_to_date,
            "failed": failed_json,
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

async fn install_one(
    ctx: &Ctx,
    db: &offlinegloss_core::userdata::db::UserDb,
    client: &offlinegloss_remote::HttpClient,
    item: &CatalogItem,
    cancel: &CancelFlag,
) -> CliResult<u64> {
    let part = item.part_path(&ctx.paths);
    let mut reporter = ProgressReporter::new(ctx, item);
    download(client, &item.url, &part, |p| reporter.update(p), cancel).await?;
    reporter.finish();
    if !ctx.out.json {
        eprintln!("Verifying and installing {}…", item.id);
    }
    let meta = install_from_part(db, &ctx.paths, item, &part, cancel)?;
    Ok(meta.entry_count)
}

/// Download progress on stderr: a bar on terminals, plain lines otherwise,
/// nothing with `--json`.
struct ProgressReporter {
    bar: Option<ProgressBar>,
    plain: bool,
    started: bool,
    id: String,
}

impl ProgressReporter {
    fn new(ctx: &Ctx, item: &CatalogItem) -> Self {
        let tty = std::io::stderr().is_terminal();
        let bar = (!ctx.out.json && tty).then(|| {
            let b = ProgressBar::new(item.download_size);
            b.set_style(
                ProgressStyle::with_template(
                    "{msg} [{bar:30}] {bytes}/{total_bytes} {binary_bytes_per_sec} {eta}",
                )
                .expect("valid template")
                .progress_chars("=> "),
            );
            b.set_message(item.id.clone());
            b
        });
        if !ctx.out.json && !tty {
            eprintln!(
                "Downloading {} {} ({})",
                item.id,
                item.version,
                human_bytes(item.download_size)
            );
        }
        Self {
            bar,
            plain: !ctx.out.json && !tty,
            started: false,
            id: item.id.clone(),
        }
    }

    fn update(&mut self, p: Progress) {
        if !self.started {
            self.started = true;
            if p.resumed {
                let msg = format!("{} resumed at {}", self.id, human_bytes(p.downloaded));
                match &self.bar {
                    Some(b) => b.set_message(msg),
                    None if self.plain => eprintln!("{msg}"),
                    None => {}
                }
            }
        }
        if let Some(b) = &self.bar {
            if let Some(t) = p.total {
                b.set_length(t);
            }
            b.set_position(p.downloaded);
        }
    }

    fn finish(&self) {
        if let Some(b) = &self.bar {
            b.finish_and_clear();
        }
    }
}

// ---------------------------------------------------------------- local management

fn item_json(d: &InstalledDict) -> Value {
    json!({
        "id": d.id, "name": d.meta.name, "version": d.version, "origin": d.origin,
        "source_langs": d.meta.source_langs, "target_langs": d.meta.target_langs,
        "entries": d.meta.entry_count, "enabled": d.enabled, "position": d.position,
    })
}

fn list(ctx: &Ctx) -> CliResult {
    let listing = registry::list(&ctx.db()?, &ctx.paths)?;
    for id in &listing.pruned {
        eprintln!(
            "warning: dictionary '{id}' was removed from the list because its file is missing"
        );
    }
    if ctx.out.json {
        let items: Vec<Value> = listing.dictionaries.iter().map(item_json).collect();
        ctx.out.print_json(&json!({ "dictionaries": items }));
        return Ok(exit::OK);
    }
    if listing.dictionaries.is_empty() {
        println!("No dictionaries installed. See `offlinegloss dict catalog`.");
        return Ok(exit::OK);
    }
    let rows: Vec<[String; 6]> = listing
        .dictionaries
        .iter()
        .map(|d| {
            [
                d.position.to_string(),
                d.id.clone(),
                if d.enabled { "yes" } else { "no" }.to_owned(),
                d.version.clone(),
                d.meta.entry_count.to_string(),
                d.meta.name.clone(),
            ]
        })
        .collect();
    print_table(
        ctx,
        ["#", "ID", "ENABLED", "VERSION", "ENTRIES", "NAME"],
        &rows,
    );
    Ok(exit::OK)
}

fn info(ctx: &Ctx, id: &str) -> CliResult {
    let d = registry::info(&ctx.db()?, &ctx.paths, id)?;
    let m = &d.meta;
    if ctx.out.json {
        let mut v = item_json(&d);
        let o = v.as_object_mut().expect("object");
        o.insert("installed_at".into(), json!(d.installed_at));
        o.insert("license".into(), json!(m.license));
        o.insert("attribution".into(), json!(m.attribution));
        o.insert("source_url".into(), json!(m.source_url));
        o.insert("built_at".into(), json!(m.built_at));
        ctx.out.print_json(&v);
        return Ok(exit::OK);
    }
    let none = "—".to_owned();
    let lines = [
        ("id", d.id.clone()),
        ("name", m.name.clone()),
        ("version", d.version.clone()),
        ("origin", d.origin.clone()),
        ("languages", langs(&m.source_langs, &m.target_langs)),
        ("entries", m.entry_count.to_string()),
        ("enabled", if d.enabled { "yes" } else { "no" }.into()),
        ("position", d.position.to_string()),
        ("installed", d.installed_at.clone()),
        ("license", m.license.clone().unwrap_or_else(|| none.clone())),
        (
            "attribution",
            m.attribution.clone().unwrap_or_else(|| none.clone()),
        ),
        ("source", m.source_url.clone().unwrap_or(none)),
    ];
    for (k, v) in lines {
        println!("{:<12} {v}", ctx.out.bold(&format!("{k}:")));
    }
    Ok(exit::OK)
}

fn set_enabled(ctx: &Ctx, id: &str, enabled: bool) -> CliResult {
    registry::set_enabled(&ctx.db()?, id, enabled)?;
    let verb = if enabled { "Enabled" } else { "Disabled" };
    report_one(ctx, id, &format!("{verb} {id}."))
}

fn report_one(ctx: &Ctx, id: &str, message: &str) -> CliResult {
    if ctx.out.json {
        let d = registry::get(&ctx.db()?, &ctx.paths, id)?;
        ctx.out.print_json(&item_json(&d));
    } else {
        println!("{message}");
    }
    Ok(exit::OK)
}

/// Asks a yes/no question on stderr; `false` unless the answer is yes.
fn confirm(question: &str) -> bool {
    eprint!("{question} [y/N] ");
    let _ = std::io::stderr().flush();
    let mut answer = String::new();
    let _ = std::io::stdin().lock().read_line(&mut answer);
    matches!(answer.trim(), "y" | "Y" | "yes" | "Yes")
}

fn interactive() -> bool {
    std::io::stdin().is_terminal() && std::io::stderr().is_terminal()
}

fn import(ctx: &Ctx, path: &Path, id: Option<String>, mut replace: bool) -> CliResult {
    let ifo = Ifo::read(path)?;
    let mut opts = ImportOptions {
        id,
        replace,
        ..Default::default()
    };
    let id = stardict::import_id(&ifo, &opts)?;
    if !replace && registry::exists(&ctx.db()?, &id)? && interactive() && !ctx.out.json {
        if !confirm(&format!("Replace existing dictionary '{id}'?")) {
            eprintln!("Not imported.");
            return Ok(exit::OK);
        }
        replace = true;
    }
    opts.replace = replace;
    if !ctx.out.json {
        eprintln!("Importing {}…", ifo.bookname);
    }

    let cancel = CancelFlag::new();
    let (paths, path) = (ctx.paths.clone(), path.to_path_buf());
    let report = with_runtime_value(|| async {
        {
            let cancel = cancel.clone();
            tokio::spawn(async move {
                if tokio::signal::ctrl_c().await.is_ok() {
                    cancel.cancel();
                }
            });
        }
        let cancel = cancel.clone();
        tokio::task::spawn_blocking(move || {
            let db = offlinegloss_core::userdata::db::UserDb::open(&paths.user_db())?;
            stardict::import(&db, &paths, &path, &opts, &cancel)
        })
        .await
        .map_err(|e| CliError::Usage(format!("import task failed: {e}")))?
        .map_err(CliError::from)
    })?;

    if ctx.out.json {
        ctx.out.print_json(&json!({
            "id": report.meta.id,
            "name": report.meta.name,
            "entries": report.imported,
            "skipped": report.skipped,
            "synonyms": report.synonyms,
        }));
    } else {
        println!(
            "Imported {}: {} entries ({} skipped) as '{}'.",
            report.meta.name, report.imported, report.skipped, report.meta.id
        );
    }
    Ok(exit::OK)
}

fn remove(ctx: &Ctx, id: &str, yes: bool) -> CliResult {
    let db = ctx.db()?;
    let d = registry::get(&db, &ctx.paths, id)?;
    if !yes {
        if !std::io::stdin().is_terminal() {
            return Err(CliError::Usage(format!(
                "refusing to remove '{id}' without confirmation; pass --yes"
            )));
        }
        if !confirm(&format!(
            "Remove dictionary '{id}' ({}) and delete its data?",
            d.meta.name
        )) {
            eprintln!("Not removed.");
            return Ok(exit::OK);
        }
    }
    registry::remove(&db, &ctx.paths, id)?;
    if ctx.out.json {
        ctx.out.print_json(&json!({ "removed": id }));
    } else {
        println!("Removed {id}.");
    }
    Ok(exit::OK)
}

// ---------------------------------------------------------------- helpers

fn print_table<const N: usize>(ctx: &Ctx, header: [&str; N], rows: &[[String; N]]) {
    let mut widths = header.map(|h| h.chars().count());
    for r in rows {
        for (w, c) in widths.iter_mut().zip(r) {
            *w = (*w).max(c.chars().count());
        }
    }
    let line = |cells: Vec<String>| {
        let mut s = String::new();
        for (i, c) in cells.iter().enumerate() {
            if i + 1 == N {
                s.push_str(c);
            } else {
                let pad = widths[i] - c.chars().count();
                s.push_str(c);
                s.push_str(&" ".repeat(pad + 2));
            }
        }
        s
    };
    println!(
        "{}",
        ctx.out
            .dim(&line(header.iter().map(|h| h.to_string()).collect()))
    );
    for r in rows {
        println!("{}", line(r.to_vec()));
    }
}

pub fn human_bytes(n: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut v = n as f64;
    let mut u = 0;
    while v >= 1000.0 && u < UNITS.len() - 1 {
        v /= 1000.0;
        u += 1;
    }
    if u == 0 {
        format!("{n} B")
    } else {
        format!("{v:.1} {}", UNITS[u])
    }
}
