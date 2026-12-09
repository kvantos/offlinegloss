//! `eval` (specs/002-local-llm contracts/cli.md `eval`).

use std::path::PathBuf;

use clap::{Args, ValueEnum};
use offlinegloss_core::dict::registry as dict_registry;
use offlinegloss_core::llm::eval::{self, EvalKind, EvalSet};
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
pub struct EvalArgs {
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

pub fn run(ctx: &Ctx, args: &EvalArgs) -> CliResult {
    let only = args.only.map(|o| match o {
        Only::Translate => EvalKind::Translate,
        Only::Explain => EvalKind::Explain,
    });
    let limit = args.limit.map(|n| n as usize);
    let items = EvalSet::v1().items(only, limit);
    let out_dir = match &args.out {
        Some(d) => d.clone(),
        None => ctx.paths.eval_dir(),
    };
    std::fs::create_dir_all(&out_dir)
        .map_err(|e| CliError::Usage(format!("cannot create {}: {e}", out_dir.display())))?;

    let interrupt = Interrupt::install(true);
    let model = engine::select_model(ctx, &args.engine, "Evaluation")?;
    let engine = engine::load(ctx, &args.engine, &model, &interrupt.cancel)?;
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
    let io_err = |p: &PathBuf, e: std::io::Error| {
        CliError::Usage(format!("cannot write {}: {e}", p.display()))
    };
    let mut jsonl = std::io::BufWriter::new(
        std::fs::File::create(&jsonl_path).map_err(|e| io_err(&jsonl_path, e))?,
    );
    if !ctx.out.json {
        eprintln!(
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
                eprintln!(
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

    if ctx.out.json {
        ctx.out.print_json(&json!({
            "report": md_path,
            "jsonl": jsonl_path,
            "model": model.id,
            "eval_set": eval::EVAL_SET_VERSION,
            "planned": report.planned,
            "done": report.items.len(),
            "incomplete": report.incomplete,
            "items": report.items,
        }));
    } else {
        crate::out!("{}", eval::render_summary(&report));
        eprintln!("Report: {}", md_path.display());
        eprintln!("Items:  {}", jsonl_path.display());
        if report.incomplete {
            eprintln!(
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
