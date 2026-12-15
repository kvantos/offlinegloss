//! `history` commands (contracts/cli.md "History & favorites"; 002 adds AI items).

use std::io::IsTerminal;

use clap::{Args, Subcommand, ValueEnum};
use offlinegloss_core::lang::Lang;
use offlinegloss_core::llm::eval::explanation_line;
use offlinegloss_core::llm::explain::Explanation;
use offlinegloss_core::userdata::ai_history::{
    self, AiItem, AiKind, HistoryEntry, HistoryKind, NewAiItem,
};
use offlinegloss_core::userdata::history;
use serde_json::{Value, json};

use super::{Ctx, confirm, print_table};
use crate::output::{CliError, CliResult, exit};

#[derive(Debug, Args)]
pub struct HistoryArgs {
    #[command(subcommand)]
    cmd: HistoryCmd,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum KindArg {
    All,
    Lookup,
    Translate,
    Explain,
}

#[derive(Debug, Subcommand)]
enum HistoryCmd {
    /// List recent lookups, translations and explanations, newest first
    List {
        /// Only items containing this text
        #[arg(long)]
        search: Option<String>,
        #[arg(long, default_value_t = 50)]
        limit: usize,
        /// Only this kind of item
        #[arg(long, value_enum, default_value_t = KindArg::All)]
        kind: KindArg,
    },
    /// Show a translation or explanation in full
    Show {
        /// Item id (as in `history list`)
        id: i64,
    },
    /// Delete one word (all its lookups) or one AI item (--id)
    Delete {
        #[arg(required_unless_present = "id")]
        query: Option<String>,
        /// Only the entry for this language (default: all languages)
        #[arg(long, conflicts_with = "id")]
        lang: Option<Lang>,
        /// Delete the translation or explanation with this id
        #[arg(long, conflicts_with = "query")]
        id: Option<i64>,
    },
    /// Delete the whole history (favorites are kept)
    Clear {
        /// Do not ask for confirmation
        #[arg(long)]
        yes: bool,
    },
}

/// `2026-12-06T10:15:30.123Z` → `2026-12-06 10:15`.
pub fn short_time(rfc3339: &str) -> String {
    rfc3339.get(..16).unwrap_or(rfc3339).replace('T', " ")
}

/// Saves a completed AI result unless history is off (`--no-history`,
/// `history.enabled = false`). A failure only warns: the result was already shown.
pub fn record_ai(ctx: &Ctx, item: &NewAiItem<'_>) {
    if ctx.no_history || !ctx.settings.history.enabled {
        return;
    }
    let result = ctx
        .db()
        .map_err(|e| e.message())
        .and_then(|db| ai_history::record(&db, item).map_err(|e| e.to_string()));
    if let Err(e) = result {
        crate::errln!("warning: could not record history: {e}");
    }
}

/// One line of an AI result: the translation, or `lemma (pos): senses`.
pub fn result_line(item: &AiItem) -> String {
    match item.kind {
        AiKind::Translate => item.result.clone(),
        AiKind::Explain => serde_json::from_str::<Explanation>(&item.result)
            .map_or_else(|_| item.result.clone(), |x| explanation_line(&x.body)),
    }
}

/// Fields shared by `history list` and `fav list` for AI items. The 001 fields (`query`,
/// `lang`) are filled too so existing consumers keep working.
pub fn ai_json(item: &AiItem) -> Value {
    json!({
        "kind": item.kind,
        "id": item.id,
        "query": item.input,
        "lang": item.source_lang,
        "context": item.context,
        "source_lang": item.source_lang,
        "target_lang": item.target_lang,
        "result": result_line(item),
        "model": item.model_id,
        "server": item.server,
        "favorite": item.favorite,
    })
}

fn one_line(s: &str, max: usize) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    match s.char_indices().nth(max) {
        Some((i, _)) => format!("{}…", &s[..i]),
        None => s,
    }
}

/// `input → result` for tables, with `via host:port` for items made on a server
/// (specs/003-home-server contracts/cli.md `history`).
pub fn ai_summary(item: &AiItem) -> String {
    let mut s = format!(
        "{} → {}",
        one_line(&item.input, 30),
        one_line(&result_line(item), 40)
    );
    if let Some(server) = &item.server {
        s.push_str(&format!("  via {server}"));
    }
    s
}

pub fn run(ctx: &Ctx, args: &HistoryArgs) -> CliResult {
    let db = ctx.db()?;
    match &args.cmd {
        HistoryCmd::List {
            search,
            limit,
            kind,
        } => {
            let kind = match kind {
                KindArg::All => HistoryKind::All,
                KindArg::Lookup => HistoryKind::Lookup,
                KindArg::Translate => HistoryKind::Ai(AiKind::Translate),
                KindArg::Explain => HistoryKind::Ai(AiKind::Explain),
            };
            let items = ai_history::merged(&db, kind, search.as_deref(), *limit)?;
            if ctx.out.json {
                let items: Vec<Value> = items
                    .iter()
                    .map(|e| match e {
                        HistoryEntry::Lookup(h) => {
                            let mut v = serde_json::to_value(h).expect("serializable");
                            v["kind"] = json!("lookup");
                            v
                        }
                        HistoryEntry::Ai(a) => {
                            let mut v = ai_json(a);
                            v["first_at"] = json!(a.created_at);
                            v["last_at"] = json!(a.created_at);
                            v["count"] = json!(1);
                            v
                        }
                    })
                    .collect();
                ctx.out.print_json(&json!({ "items": items }));
            } else if items.is_empty() {
                crate::outln!("History is empty.");
            } else {
                let rows: Vec<[String; 5]> = items
                    .iter()
                    .map(|e| match e {
                        HistoryEntry::Lookup(h) => [
                            short_time(&h.last_at),
                            "lookup".into(),
                            h.lang.clone(),
                            h.count.to_string(),
                            h.query.clone(),
                        ],
                        HistoryEntry::Ai(a) => [
                            short_time(&a.created_at),
                            format!("{} #{}", a.kind.as_str(), a.id),
                            format!("{}→{}", a.source_lang, a.target_lang),
                            String::new(),
                            ai_summary(a),
                        ],
                    })
                    .collect();
                print_table(ctx, ["LAST", "KIND", "LANG", "COUNT", "QUERY"], &rows);
            }
        }
        HistoryCmd::Show { id } => {
            let item = ai_history::get(&db, *id)?.ok_or_else(|| {
                CliError::Core(offlinegloss_core::CoreError::NotFound(format!(
                    "history item #{id} does not exist"
                )))
            })?;
            show(ctx, &item);
        }
        HistoryCmd::Delete { query, lang, id } => match (id, query) {
            (Some(id), _) => {
                ai_history::delete(&db, *id)?;
                if ctx.out.json {
                    ctx.out.print_json(&json!({ "deleted": 1, "id": id }));
                } else {
                    crate::outln!("Deleted history item #{id}.");
                }
            }
            (None, Some(query)) => {
                let n = history::delete(&db, query, lang.map(|l| l.as_str()))?;
                if ctx.out.json {
                    ctx.out.print_json(&json!({ "deleted": n }));
                } else {
                    crate::outln!("Deleted '{query}' from the history.");
                }
            }
            (None, None) => unreachable!("clap requires QUERY or --id"),
        },
        HistoryCmd::Clear { yes } => {
            if !yes {
                if !std::io::stdin().is_terminal() {
                    return Err(CliError::Usage(
                        "refusing to clear the history without confirmation; pass --yes".into(),
                    ));
                }
                if !confirm(
                    "Delete the whole history (lookups, translations and explanations)? \
                     Favorites are kept.",
                ) {
                    crate::errln!("History not cleared.");
                    return Ok(exit::OK);
                }
            }
            let n = history::clear(&db)? + ai_history::clear(&db)?;
            if ctx.out.json {
                ctx.out.print_json(&json!({ "cleared": n }));
            } else {
                crate::outln!("Cleared {n} history entries.");
            }
        }
    }
    Ok(exit::OK)
}

fn show(ctx: &Ctx, item: &AiItem) {
    let explanation = (item.kind == AiKind::Explain)
        .then(|| serde_json::from_str::<Explanation>(&item.result).ok())
        .flatten();
    if ctx.out.json {
        let mut v = ai_json(item);
        v["created_at"] = json!(item.created_at);
        v["prompt_version"] = json!(item.prompt_version);
        match &explanation {
            Some(x) => v["explanation"] = serde_json::to_value(x).expect("serializable"),
            None => v["result"] = json!(item.result),
        }
        ctx.out.print_json(&v);
        return;
    }
    let out = &ctx.out;
    crate::outln!(
        "{}",
        out.dim(&format!(
            "#{} {} · {} → {} · {}{} · {}",
            item.id,
            item.kind.as_str(),
            item.source_lang,
            item.target_lang,
            item.model_id,
            item.server
                .as_deref()
                .map_or_else(String::new, |s| format!(" via {s}")),
            short_time(&item.created_at)
        ))
    );
    match (item.kind, explanation) {
        (AiKind::Explain, Some(x)) => {
            crate::outln!("{}", out.bold(&x.word));
            if let Some(c) = &x.context {
                crate::outln!("Context: {c}");
            }
            if x.dictionary.is_empty() {
                crate::outln!("Not in installed dictionaries.");
            } else {
                super::lookup::print_hits(ctx, &x.dictionary);
            }
            crate::outln!(
                "{}",
                out.dim(&format!("── AI explanation ({}) ──", x.model_id))
            );
            super::explain::print_explanation(ctx, &x);
        }
        _ => {
            crate::outln!("{}", item.input);
            crate::outln!("{}", out.dim("──"));
            crate::outln!("{}", item.result);
        }
    }
}
