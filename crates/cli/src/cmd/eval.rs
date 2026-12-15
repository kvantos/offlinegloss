//! `eval` (specs/002-local-llm contracts/cli.md `eval`) and `eval compare`
//! (specs/007-model-choices contracts/cli.md).

use std::path::{Path, PathBuf};

use clap::{Args, Subcommand, ValueEnum};
use offlinegloss_core::dict::registry as dict_registry;
use offlinegloss_core::llm::ModelKind;
use offlinegloss_core::llm::eval::{self, EvalKind, EvalSet, EvalSummary};
use serde_json::json;

use super::Ctx;
use crate::engine::{self, EngineArgs, Interrupt};
use crate::output::{CliError, CliResult, exit};

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum Only {
    Translate,
    Explain,
}

#[derive(Debug, Args)]
#[command(args_conflicts_with_subcommands = true)]
pub struct EvalArgs {
    #[command(subcommand)]
    pub cmd: Option<EvalCmd>,
    /// Directory for the report files (default: <data>/eval)
    #[arg(long, value_name = "DIR")]
    pub out: Option<PathBuf>,
    /// Run only translations or only word explanations
    #[arg(long, value_enum)]
    pub only: Option<Only>,
    /// Only the first N items per direction and per word language (quick check)
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u32).range(1..))]
    pub limit: Option<u32>,
    #[command(flatten)]
    pub engine: EngineArgs,
}

#[derive(Debug, Subcommand)]
pub enum EvalCmd {
    /// Put evaluation runs of several models side by side
    Compare {
        /// A .summary.json file, or a report (.md, .jsonl or stem) next to one
        #[arg(required = true, num_args = 2.., value_name = "REPORT")]
        reports: Vec<PathBuf>,
        /// Directory for the comparison file (default: <data>/eval)
        #[arg(long, value_name = "DIR")]
        out: Option<PathBuf>,
    },
}

pub fn run(ctx: &Ctx, args: &EvalArgs) -> CliResult {
    if let Some(EvalCmd::Compare { reports, out }) = &args.cmd {
        return compare(ctx, reports, out.as_deref());
    }
    let only = args.only.map(|o| match o {
        Only::Translate => EvalKind::Translate,
        Only::Explain => EvalKind::Explain,
    });
    let limit = args.limit.map(|n| n as usize);
    let out_dir = match &args.out {
        Some(d) => d.clone(),
        None => ctx.paths.eval_dir(),
    };
    std::fs::create_dir_all(&out_dir)
        .map_err(|e| CliError::Usage(format!("cannot create {}: {e}", out_dir.display())))?;

    let interrupt = Interrupt::install(true);
    let model = engine::select_model(ctx, &args.engine, "Evaluation")?;
    let kind = model.meta.kind;
    if kind == ModelKind::Translation && only == Some(EvalKind::Explain) {
        return Err(CliError::Usage(format!(
            "{} is a translation-only model; it cannot explain words",
            model.id
        )));
    }
    let items = EvalSet::v1().items_for(kind, only, limit);
    let backend = engine::backend(ctx, &args.engine);
    let mut view = engine::LoadView::new(ctx);
    let engine = backend.load_engine(&model, &interrupt.cancel, &mut |ev| view.on_event(&ev));
    view.finish();
    let engine = engine?;
    let db = ctx.db()?;
    let dicts = dict_registry::open_enabled(&db, &ctx.paths, &[])?;

    let header = eval::header(
        engine.model_info(),
        &model.name,
        &model.version,
        model.sha256.clone(),
        limit,
        only,
    );
    let stem = eval::report_stem_now(&model.id);
    let jsonl_path = out_dir.join(format!("{stem}.jsonl"));
    let md_path = out_dir.join(format!("{stem}.md"));
    let summary_path = out_dir.join(format!("{stem}.summary.json"));
    let io_err = |p: &PathBuf, e: std::io::Error| {
        CliError::Usage(format!("cannot write {}: {e}", p.display()))
    };
    let mut jsonl = std::io::BufWriter::new(
        std::fs::File::create(&jsonl_path).map_err(|e| io_err(&jsonl_path, e))?,
    );
    if !ctx.out.json {
        crate::errln!(
            "Evaluating {} on eval set v{} ({} items). Ctrl-C stops after the current item.",
            model.id,
            eval::EVAL_SET_VERSION,
            items.len()
        );
    }
    let json = ctx.out.json;
    let report = eval::run(
        engine.as_ref(),
        header,
        &items,
        &dicts,
        &interrupt.cancel,
        &mut jsonl,
        &mut |done, planned, r| {
            if !json {
                let mark = match (r.error.is_some(), r.in_target_lang, r.structured) {
                    (true, _, _) => " error",
                    (_, Some(false), _) => " wrong language",
                    (_, _, Some(false)) => " unstructured",
                    _ => "",
                };
                crate::errln!(
                    "[{done}/{planned}] {} {:.1} s{mark}",
                    r.id,
                    r.total_ms as f64 / 1000.0
                );
            }
        },
    )
    .map_err(|e| io_err(&jsonl_path, e))?;
    drop(jsonl);
    std::fs::write(&md_path, eval::render_markdown(&report)).map_err(|e| io_err(&md_path, e))?;
    let summary = eval::summary(&report);
    let mut text = serde_json::to_string_pretty(&summary).expect("summary serializes");
    text.push('\n');
    std::fs::write(&summary_path, text).map_err(|e| io_err(&summary_path, e))?;

    if ctx.out.json {
        ctx.out.print_json(&json!({
            "report": md_path,
            "jsonl": jsonl_path,
            "summary": summary_path,
            "kind": kind,
            "model": model.id,
            "eval_set": eval::EVAL_SET_VERSION,
            "planned": report.planned,
            "done": report.items.len(),
            "incomplete": report.incomplete,
            "items": report.items,
        }));
    } else {
        crate::out!("{}", eval::render_summary(&report));
        crate::errln!("Report: {}", md_path.display());
        crate::errln!("Items:  {}", jsonl_path.display());
        crate::errln!("Summary: {}", summary_path.display());
        if report.incomplete {
            crate::errln!(
                "Stopped: the report covers {} of {} items.",
                report.items.len(),
                report.planned
            );
        }
    }
    Ok(if report.incomplete {
        exit::CANCELLED
    } else {
        exit::OK
    })
}

/// The `.summary.json` for a REPORT argument: the file itself, or the sibling of a report
/// stem, `.md` or `.jsonl`.
fn summary_path(p: &Path) -> PathBuf {
    let name = p
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if name.ends_with(".summary.json") {
        return p.to_owned();
    }
    let stem = name
        .strip_suffix(".md")
        .or_else(|| name.strip_suffix(".jsonl"))
        .unwrap_or(&name);
    p.with_file_name(format!("{stem}.summary.json"))
}

fn read_summary(arg: &Path) -> CliResult<EvalSummary> {
    let path = summary_path(arg);
    let text = std::fs::read_to_string(&path).map_err(|_| {
        CliError::Data(format!(
            "{}: no summary (re-run eval with this version)",
            arg.display()
        ))
    })?;
    serde_json::from_str(&text)
        .map_err(|e| CliError::Data(format!("{}: unreadable summary: {e}", path.display())))
}

/// `eval compare` (specs/007-model-choices contracts/cli.md).
fn compare(ctx: &Ctx, reports: &[PathBuf], out: Option<&Path>) -> CliResult {
    let summaries = reports
        .iter()
        .map(|p| read_summary(p))
        .collect::<CliResult<Vec<_>>>()?;
    let c = eval::compare(summaries).map_err(CliError::Usage)?;
    let out_dir = out.map_or_else(|| ctx.paths.eval_dir(), Path::to_owned);
    std::fs::create_dir_all(&out_dir)
        .map_err(|e| CliError::Usage(format!("cannot create {}: {e}", out_dir.display())))?;
    // `<timestamp>-compare`, like report stems.
    let path = out_dir.join(format!("{}.md", eval::report_stem_now("compare")));
    std::fs::write(&path, eval::render_comparison_markdown(&c))
        .map_err(|e| CliError::Usage(format!("cannot write {}: {e}", path.display())))?;
    if ctx.out.json {
        ctx.out.print_json(&json!({
            "set_version": c.set_version,
            "models": c.models,
            "rows": c.rows,
            "file": path,
        }));
    } else {
        crate::out!("{}", eval::render_comparison_table(&c));
        crate::errln!("Comparison: {}", path.display());
    }
    Ok(exit::OK)
}
