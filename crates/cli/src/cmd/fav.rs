//! `fav` commands (contracts/cli.md "History & favorites").

use clap::{Args, Subcommand};
use offlinegloss_core::lang::{Lang, detect_script};
use offlinegloss_core::userdata::ai_history::{self, AiItem};
use offlinegloss_core::userdata::favorites::{self, Favorite};
use serde_json::json;

use super::{Ctx, history};

enum Fav<'a> {
    Word(&'a Favorite),
    Ai(&'a AiItem),
}
use crate::output::{CliResult, exit};

#[derive(Debug, Args)]
pub struct FavArgs {
    #[command(subcommand)]
    cmd: FavCmd,
}

#[derive(Debug, Args)]
struct Target {
    #[arg(required_unless_present = "id")]
    query: Option<String>,
    /// Language of the word (default: detected from its script)
    #[arg(long, conflicts_with = "id")]
    lang: Option<Lang>,
    /// Star one dictionary entry: its dictionary id…
    #[arg(long, requires = "headword", value_name = "ID")]
    dict: Option<String>,
    /// …and headword
    #[arg(long, requires = "dict", value_name = "WORD")]
    headword: Option<String>,
    /// Mark the translation or explanation with this history id instead
    #[arg(long, conflicts_with_all = ["query", "dict"])]
    id: Option<i64>,
}

impl Target {
    fn query(&self) -> &str {
        self.query.as_deref().unwrap_or_default()
    }

    fn lang(&self) -> &'static str {
        self.lang
            .or_else(|| detect_script(self.query()).lang())
            .map_or("und", |l| l.as_str())
    }

    fn entry(&self) -> favorites::EntryRef<'_> {
        self.dict.as_deref().zip(self.headword.as_deref())
    }
}

#[derive(Debug, Subcommand)]
enum FavCmd {
    /// Add a word, one dictionary entry, or an AI result (--id) to favorites
    Add(Target),
    /// Remove a favorite
    Remove(Target),
    /// List favorites, newest first
    List,
}

pub fn run(ctx: &Ctx, args: &FavArgs) -> CliResult {
    let db = ctx.db()?;
    match &args.cmd {
        FavCmd::Add(Target { id: Some(id), .. }) => {
            let was = ai_history::get(&db, *id)?.is_some_and(|i| i.favorite);
            ai_history::set_favorite(&db, *id, true)?;
            if ctx.out.json {
                ctx.out.print_json(&json!({ "added": !was, "id": id }));
            } else if was {
                crate::outln!("History item #{id} is already a favorite.");
            } else {
                crate::outln!("Added history item #{id} to favorites.");
            }
        }
        FavCmd::Remove(Target { id: Some(id), .. }) => {
            ai_history::set_favorite(&db, *id, false)?;
            if ctx.out.json {
                ctx.out.print_json(&json!({ "removed": id }));
            } else {
                crate::outln!("Removed history item #{id} from favorites.");
            }
        }
        FavCmd::Add(t) => {
            let added = favorites::add(&db, t.query(), t.lang(), t.entry())?;
            if ctx.out.json {
                ctx.out.print_json(
                    &json!({ "added": added, "query": t.query().trim(), "lang": t.lang() }),
                );
            } else if added {
                crate::outln!("Added '{}' to favorites.", t.query().trim());
            } else {
                crate::outln!("'{}' is already a favorite.", t.query().trim());
            }
        }
        FavCmd::Remove(t) => {
            favorites::remove(&db, t.query(), t.lang(), t.entry())?;
            if ctx.out.json {
                ctx.out
                    .print_json(&json!({ "removed": t.query().trim(), "lang": t.lang() }));
            } else {
                crate::outln!("Removed '{}' from favorites.", t.query().trim());
            }
        }
        FavCmd::List => {
            let words = favorites::list(&db)?;
            let ai = ai_history::favorites(&db)?;
            // Merged newest first: words by when they were starred, AI items by when they
            // were made.
            let mut all: Vec<(&str, Fav<'_>)> = words
                .iter()
                .map(|f| (f.added_at.as_str(), Fav::Word(f)))
                .chain(ai.iter().map(|a| (a.created_at.as_str(), Fav::Ai(a))))
                .collect();
            all.sort_by(|a, b| b.0.cmp(a.0));
            if ctx.out.json {
                let items: Vec<serde_json::Value> = all
                    .iter()
                    .map(|(_, f)| match f {
                        Fav::Word(w) => {
                            let mut v = serde_json::to_value(w).expect("serializable");
                            v["kind"] = json!("word");
                            v
                        }
                        Fav::Ai(a) => {
                            let mut v = history::ai_json(a);
                            v["added_at"] = json!(a.created_at);
                            v
                        }
                    })
                    .collect();
                ctx.out.print_json(&json!({ "items": items }));
            } else if all.is_empty() {
                crate::outln!("No favorites yet. Add one with `offlinegloss fav add <WORD>`.");
            } else {
                for (_, f) in &all {
                    match f {
                        Fav::Word(f) => {
                            let mut line =
                                format!("{}  {}", ctx.out.bold(&f.query), ctx.out.dim(&f.lang));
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
                        Fav::Ai(a) => crate::outln!(
                            "{}  {}",
                            history::ai_summary(a),
                            ctx.out.dim(&format!("#{} {}", a.id, a.kind.as_str()))
                        ),
                    }
                }
            }
        }
    }
    Ok(exit::OK)
}
