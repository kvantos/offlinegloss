//! `fav` commands (contracts/cli.md "History & favorites").

use clap::{Args, Subcommand};
use offlinegloss_core::lang::{Lang, detect_script};
use offlinegloss_core::userdata::favorites;
use serde_json::json;

use super::Ctx;
use crate::output::{CliResult, exit};

#[derive(Debug, Args)]
pub struct FavArgs {
    #[command(subcommand)]
    cmd: FavCmd,
}

#[derive(Debug, Args)]
struct Target {
    query: String,
    /// Language of the word (default: detected from its script)
    #[arg(long)]
    lang: Option<Lang>,
    /// Star one dictionary entry: its dictionary id…
    #[arg(long, requires = "headword", value_name = "ID")]
    dict: Option<String>,
    /// …and headword
    #[arg(long, requires = "dict", value_name = "WORD")]
    headword: Option<String>,
}

impl Target {
    fn lang(&self) -> &'static str {
        self.lang
            .or_else(|| detect_script(&self.query).lang())
            .map_or("und", |l| l.as_str())
    }

    fn entry(&self) -> favorites::EntryRef<'_> {
        self.dict.as_deref().zip(self.headword.as_deref())
    }
}

#[derive(Debug, Subcommand)]
enum FavCmd {
    /// Add a word (or one dictionary entry) to favorites
    Add(Target),
    /// Remove a favorite
    Remove(Target),
    /// List favorites, newest first
    List,
}

pub fn run(ctx: &Ctx, args: &FavArgs) -> CliResult {
    let db = ctx.db()?;
    match &args.cmd {
        FavCmd::Add(t) => {
            let added = favorites::add(&db, &t.query, t.lang(), t.entry())?;
            if ctx.out.json {
                ctx.out.print_json(
                    &json!({ "added": added, "query": t.query.trim(), "lang": t.lang() }),
                );
            } else if added {
                crate::outln!("Added '{}' to favorites.", t.query.trim());
            } else {
                crate::outln!("'{}' is already a favorite.", t.query.trim());
            }
        }
        FavCmd::Remove(t) => {
            favorites::remove(&db, &t.query, t.lang(), t.entry())?;
            if ctx.out.json {
                ctx.out
                    .print_json(&json!({ "removed": t.query.trim(), "lang": t.lang() }));
            } else {
                crate::outln!("Removed '{}' from favorites.", t.query.trim());
            }
        }
        FavCmd::List => {
            let items = favorites::list(&db)?;
            if ctx.out.json {
                ctx.out.print_json(&json!({ "items": items }));
            } else if items.is_empty() {
                crate::outln!("No favorites yet. Add one with `offlinegloss fav add <WORD>`.");
            } else {
                for f in &items {
                    let mut line = format!("{}  {}", ctx.out.bold(&f.query), ctx.out.dim(&f.lang));
                    if let (Some(d), Some(h)) = (&f.dict_id, &f.headword) {
                        line.push_str(&format!("  [{d}: {h}]"));
                        if !f.dict_installed {
                            line.push_str(&format!(
                                "  {}",
                                ctx.out.dim("(dictionary not installed)")
                            ));
                        }
                    }
                    crate::outln!("{line}");
                }
            }
        }
    }
    Ok(exit::OK)
}
