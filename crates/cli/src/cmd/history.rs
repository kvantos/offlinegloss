//! `history` commands (contracts/cli.md "History & favorites").

use std::io::IsTerminal;

use clap::{Args, Subcommand};
use offlinegloss_core::lang::Lang;
use offlinegloss_core::userdata::history;
use serde_json::json;

use super::{Ctx, confirm, print_table};
use crate::output::{CliError, CliResult, exit};

#[derive(Debug, Args)]
pub struct HistoryArgs {
    #[command(subcommand)]
    cmd: HistoryCmd,
}

#[derive(Debug, Subcommand)]
enum HistoryCmd {
    /// List recent lookups, newest first
    List {
        /// Only lookups containing this text
        #[arg(long)]
        search: Option<String>,
        #[arg(long, default_value_t = 50)]
        limit: usize,
    },
    /// Delete one word from the history
    Delete {
        query: String,
        /// Only the entry for this language (default: all languages)
        #[arg(long)]
        lang: Option<Lang>,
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

pub fn run(ctx: &Ctx, args: &HistoryArgs) -> CliResult {
    let db = ctx.db()?;
    match &args.cmd {
        HistoryCmd::List { search, limit } => {
            let items = history::list(&db, search.as_deref(), *limit)?;
            if ctx.out.json {
                ctx.out.print_json(&json!({ "items": items }));
            } else if items.is_empty() {
                crate::outln!("History is empty.");
            } else {
                let rows: Vec<[String; 4]> = items
                    .iter()
                    .map(|h| {
                        [
                            short_time(&h.last_at),
                            h.lang.clone(),
                            h.count.to_string(),
                            h.query.clone(),
                        ]
                    })
                    .collect();
                print_table(ctx, ["LAST", "LANG", "COUNT", "QUERY"], &rows);
            }
        }
        HistoryCmd::Delete { query, lang } => {
            let n = history::delete(&db, query, lang.map(|l| l.as_str()))?;
            if ctx.out.json {
                ctx.out.print_json(&json!({ "deleted": n }));
            } else {
                crate::outln!("Deleted '{query}' from the history.");
            }
        }
        HistoryCmd::Clear { yes } => {
            if !yes {
                if !std::io::stdin().is_terminal() {
                    return Err(CliError::Usage(
                        "refusing to clear the history without confirmation; pass --yes".into(),
                    ));
                }
                if !confirm("Delete the whole lookup history? Favorites are kept.") {
                    eprintln!("History not cleared.");
                    return Ok(exit::OK);
                }
            }
            let n = history::clear(&db)?;
            if ctx.out.json {
                ctx.out.print_json(&json!({ "cleared": n }));
            } else {
                crate::outln!("Cleared {n} history entries.");
            }
        }
    }
    Ok(exit::OK)
}
