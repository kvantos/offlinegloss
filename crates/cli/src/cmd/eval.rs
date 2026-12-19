//! `eval` (specs/002-local-llm contracts/cli.md `eval`) and `eval compare`
//! (specs/007-model-choices contracts/cli.md).

use std::path::{Path, PathBuf};

use clap::{Args, Subcommand, ValueEnum};
use offlinegloss_core::dict::ogdict::DictKind;
use offlinegloss_core::dict::registry as dict_registry;
use offlinegloss_core::llm::ModelKind;
use offlinegloss_core::llm::eval::{self, EvalKind, EvalSet, EvalSummary};
use offlinegloss_core::phrase::checks::english_dictionaries;
use offlinegloss_core::phrase::eval as phrase_eval;
use offlinegloss_core::phrase::prompt::PHRASE_PROMPT_VERSION;
use offlinegloss_core::write::eval as write_eval;
use offlinegloss_core::write::prompt::WRITE_PROMPT_VERSION;
use serde_json::{Value, json};

use super::Ctx;
use crate::engine::{self, EngineArgs, Interrupt};
use crate::output::{CliError, CliResult, exit};

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum Only {
    Translate,
    Explain,
    Write,
    Phrase,
}

#[derive(Debug, Args)]
#[command(args_conflicts_with_subcommands = true)]
pub struct EvalArgs {
    #[command(subcommand)]
    pub cmd: Option<EvalCmd>,
    /// Directory for the report files (default: <data>/eval)
    #[arg(long, value_name = "DIR")]
    pub out: Option<PathBuf>,
    /// Run only translations or only word explanations, or the writing check or the phrase
    /// finder (each its own set)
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
        Only::Write => EvalKind::Write,
        Only::Phrase => EvalKind::Phrase,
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
    if kind == ModelKind::Translation && only == Some(EvalKind::Write) {
        return Err(CliError::Usage(format!(
            "{} is a translation-only model; it cannot check texts",
            model.id
        )));
    }
    if kind == ModelKind::Translation && only == Some(EvalKind::Phrase) {
        return Err(CliError::Usage(format!(
            "{} is a translation-only model; it cannot find phrases",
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

    let mut header = eval::header(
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
    let writing = (only == Some(EvalKind::Write)).then(write_eval::eval_set);
    if let Some(set) = &writing {
        header.eval_set = set.version;
        header.prompt_version = WRITE_PROMPT_VERSION;
        if !ctx.out.json {
            crate::errln!(
                "Evaluating {} on writing set v{}. Ctrl-C stops after the current item.",
                model.id,
                set.version
            );
        }
    } else if !ctx.out.json && only != Some(EvalKind::Phrase) {
        crate::errln!(
            "Evaluating {} on eval set v{} ({} items). Ctrl-C stops after the current item.",
            model.id,
            eval::EVAL_SET_VERSION,
            items.len()
        );
    }
    let json = ctx.out.json;
    if only == Some(EvalKind::Phrase) {
        let set = phrase_eval::eval_set();
        header.eval_set = set.version;
        header.prompt_version = PHRASE_PROMPT_VERSION;
        let thesauri = dict_registry::open_enabled_kind(&db, &ctx.paths, &[], DictKind::Thesaurus)?;
        let english = english_dictionaries(&db, &ctx.paths)?;
        if !json {
            crate::errln!(
                "Evaluating {} on phrase set v{}. Ctrl-C stops after the current item.",
                model.id,
                set.version
            );
            if thesauri.is_empty() {
                crate::errln!(
                    "note: no thesaurus installed; the words are left out (offlinegloss dict install oewn-en)"
                );
            }
            if english.is_empty() {
                crate::errln!(
                    "note: no English dictionary installed; nothing can be confirmed (offlinegloss dict install wikt-en-en)"
                );
            }
        }
        let report = phrase_eval::run(
            engine.as_ref(),
            header,
            &set,
            &thesauri,
            &english,
            &interrupt.cancel,
            &mut jsonl,
            &mut |done, planned, i| {
                if !json {
                    let mark = if i.error().is_some() { " error" } else { "" };
                    crate::errln!(
                        "[{done}/{planned}] {} {:.1} s{mark}",
                        i.label(),
                        i.ms() as f64 / 1000.0
                    );
                }
            },
        )
        .map_err(|e| io_err(&jsonl_path, e))?;
        let files = Files {
            md: md_path,
            jsonl: jsonl_path,
            summary: summary_path,
        };
        return finish(
            ctx,
            &files,
            &phrase_eval::render_markdown(&report),
            &phrase_eval::summary(&report),
            &phrase_eval::render_summary(&report),
            json!({
                "kind": EvalKind::Phrase,
                "model": model.id,
                "eval_set": set.version,
                "planned": report.planned,
                "done": report.items.len(),
                "incomplete": report.incomplete,
                "items": report.items,
            }),
        );
    }
    if let Some(set) = &writing {
        let report = write_eval::run(
            engine.as_ref(),
            header,
            set,
            &interrupt.cancel,
            &mut jsonl,
            &mut |done, planned, i| {
                if !json {
                    let mark = if i.error().is_some() { " error" } else { "" };
                    crate::errln!(
                        "[{done}/{planned}] {} {:.1} s{mark}",
                        i.label(),
                        i.ms() as f64 / 1000.0
                    );
                }
            },
        )
        .map_err(|e| io_err(&jsonl_path, e))?;
        let files = Files {
            md: md_path,
            jsonl: jsonl_path,
            summary: summary_path,
        };
        return finish(
            ctx,
            &files,
            &write_eval::render_markdown(&report),
            &write_eval::summary(&report),
            &write_eval::render_summary(&report),
            json!({
                "kind": EvalKind::Write,
                "model": model.id,
                "eval_set": set.version,
                "planned": report.planned,
                "done": report.items.len(),
                "incomplete": report.incomplete,
                "items": report.items,
            }),
        );
    }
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
    let files = Files {
        md: md_path,
        jsonl: jsonl_path,
        summary: summary_path,
    };
    finish(
        ctx,
        &files,
        &eval::render_markdown(&report),
        &eval::summary(&report),
        &eval::render_summary(&report),
        json!({
            "kind": kind,
            "model": model.id,
            "eval_set": eval::EVAL_SET_VERSION,
            "planned": report.planned,
            "done": report.items.len(),
            "incomplete": report.incomplete,
            "items": report.items,
        }),
    )
}

struct Files {
    md: PathBuf,
    jsonl: PathBuf,
    summary: PathBuf,
}

/// Writes the report and the summary of a run and prints the result: `result` with the
/// file names for `--json`, else the `table`.
fn finish(
    ctx: &Ctx,
    files: &Files,
    markdown: &str,
    summary: &impl serde::Serialize,
    table: &str,
    mut result: Value,
) -> CliResult {
    let save = |p: &Path, text: &str| {
        std::fs::write(p, text)
            .map_err(|e| CliError::Usage(format!("cannot write {}: {e}", p.display())))
    };
    save(&files.md, markdown)?;
    let mut text = serde_json::to_string_pretty(summary).expect("summary serializes");
    text.push('\n');
    save(&files.summary, &text)?;

    let incomplete = result["incomplete"] == true;
    if ctx.out.json {
        result["report"] = json!(files.md);
        result["jsonl"] = json!(files.jsonl);
        result["summary"] = json!(files.summary);
        ctx.out.print_json(&result);
    } else {
        crate::out!("{table}");
        crate::errln!("Report: {}", files.md.display());
        crate::errln!("Items:  {}", files.jsonl.display());
        crate::errln!("Summary: {}", files.summary.display());
        if incomplete {
            crate::errln!(
                "Stopped: the report covers {} of {} items.",
                result["done"],
                result["planned"]
            );
        }
    }
    Ok(if incomplete {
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

fn read_summary(arg: &Path) -> CliResult<Summary> {
    let path = summary_path(arg);
    let text = std::fs::read_to_string(&path).map_err(|_| {
        CliError::Data(format!(
            "{}: no summary (re-run eval with this version)",
            arg.display()
        ))
    })?;
    let unreadable = |e: serde_json::Error| {
        CliError::Data(format!("{}: unreadable summary: {e}", path.display()))
    };
    let v: Value = serde_json::from_str(&text).map_err(unreadable)?;
    if v["kind"] == json!(EvalKind::Phrase) {
        return Err(CliError::Usage(format!(
            "{}: phrase finder runs cannot be compared yet; read their reports",
            arg.display()
        )));
    }
    Ok(if v["kind"] == json!(EvalKind::Write) {
        Summary::Write(serde_json::from_value(v).map_err(unreadable)?)
    } else {
        Summary::Translate(serde_json::from_value(v).map_err(unreadable)?)
    })
}

enum Summary {
    Translate(EvalSummary),
    Write(write_eval::WriteSummary),
}

/// `eval compare` (specs/007-model-choices contracts/cli.md).
fn compare(ctx: &Ctx, reports: &[PathBuf], out: Option<&Path>) -> CliResult {
    let (mut plain, mut writing) = (Vec::new(), Vec::new());
    for p in reports {
        match read_summary(p)? {
            Summary::Translate(s) => plain.push(s),
            Summary::Write(s) => writing.push(s),
        }
    }
    let (markdown, table, mut result) = match (plain.is_empty(), writing.is_empty()) {
        (false, false) => {
            return Err(CliError::Usage(
                "these reports are of different kinds: writing runs can only be compared with \
                 writing runs"
                    .into(),
            ));
        }
        (true, _) => {
            let c = write_eval::compare(writing).map_err(CliError::Usage)?;
            let table = write_eval::render_comparison(&c);
            let head = format!(
                "# OfflineGloss writing comparison\n\nWriting set v{}.\n\n",
                c.set_version
            );
            (head + &table, table, json!(c))
        }
        (false, true) => {
            let c = eval::compare(plain).map_err(CliError::Usage)?;
            (
                eval::render_comparison_markdown(&c),
                eval::render_comparison_table(&c),
                json!(c),
            )
        }
    };
    let out_dir = out.map_or_else(|| ctx.paths.eval_dir(), Path::to_owned);
    std::fs::create_dir_all(&out_dir)
        .map_err(|e| CliError::Usage(format!("cannot create {}: {e}", out_dir.display())))?;
    // `<timestamp>-compare`, like report stems.
    let path = out_dir.join(format!("{}.md", eval::report_stem_now("compare")));
    std::fs::write(&path, markdown)
        .map_err(|e| CliError::Usage(format!("cannot write {}: {e}", path.display())))?;
    if ctx.out.json {
        result["file"] = json!(path);
        ctx.out.print_json(&result);
    } else {
        crate::out!("{table}");
        crate::errln!("Comparison: {}", path.display());
    }
    Ok(exit::OK)
}
