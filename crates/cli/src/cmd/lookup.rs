//! `lookup` and `suggest` (contracts/cli.md "Lookup").

use clap::Args;
use offlinegloss_core::dict::lookup::{self, SUGGESTION_LIMIT};
use offlinegloss_core::dict::registry;
use offlinegloss_core::dict::render::entry_to_text;
use offlinegloss_core::dict::{EntryHit, LookupQuery, LookupResult, MatchKind};
use offlinegloss_core::lang::Lang;
use offlinegloss_core::userdata::history;

use super::Ctx;
use crate::output::{CliError, CliResult, exit};

fn parse_lang(s: &str) -> Result<Lang, String> {
    s.parse()
}

#[derive(Debug, Args)]
pub struct LookupArgs {
    /// Word or short phrase (Chinese characters, pinyin, Russian or English)
    pub query: String,
    /// Treat the query as this language and search only its dictionaries
    #[arg(long, value_parser = parse_lang, value_name = "zh|en|ru")]
    pub lang: Option<Lang>,
    /// Maximum number of entries
    #[arg(long, default_value_t = 20)]
    pub limit: usize,
    /// Search only this dictionary (repeatable)
    #[arg(long = "dict", value_name = "ID")]
    pub dicts: Vec<String>,
}

#[derive(Debug, Args)]
pub struct SuggestArgs {
    /// Beginning of a word
    pub prefix: String,
    #[arg(long, value_parser = parse_lang, value_name = "zh|en|ru")]
    pub lang: Option<Lang>,
    /// Maximum number of suggestions
    #[arg(long, default_value_t = SUGGESTION_LIMIT)]
    pub limit: usize,
}

const RULE_WIDTH: usize = 46;

pub fn run_lookup(ctx: &Ctx, args: &LookupArgs) -> CliResult {
    if args.query.trim().is_empty() {
        return Err(CliError::Usage("query must not be empty".into()));
    }
    let db = ctx.db()?;
    let dicts = registry::open_enabled(&db, &ctx.paths, &args.dicts)?;
    if dicts.is_empty() && !ctx.out.json {
        crate::errln!("No dictionaries are installed or enabled. See `offlinegloss dict --help`.");
    }
    let query = LookupQuery {
        text: args.query.clone(),
        lang: args.lang,
        limit: args.limit,
        dicts: args.dicts.clone(),
    };
    let result = lookup::lookup(&dicts, &query)?;
    if !result.hits.is_empty() && !ctx.no_history && ctx.settings.history.enabled {
        // Latin text that matched by pinyin is a Chinese word typed in pinyin.
        let by_pinyin = matches!(result.hits[0].matched, MatchKind::Pinyin);
        let lang = args
            .lang
            .or(if by_pinyin {
                Some(Lang::Zh)
            } else {
                result.detected_lang
            })
            .map_or("und", |l| l.as_str());
        // History is a convenience: a failure to record must not fail the lookup.
        if let Err(e) = history::record(&db, &args.query, lang) {
            crate::errln!("warning: could not record history: {e}");
        }
    }
    if ctx.out.json {
        ctx.out.print_json(&result);
    } else {
        print_result(ctx, &result);
    }
    Ok(if result.hits.is_empty() {
        exit::NOT_FOUND
    } else {
        exit::OK
    })
}

fn print_result(ctx: &Ctx, r: &LookupResult) {
    let out = &ctx.out;
    if r.hits.is_empty() {
        crate::outln!("Not found: {}", out.bold(&r.query));
        if !r.suggestions.is_empty() {
            crate::outln!("Did you mean: {}", r.suggestions.join(", "));
        }
        return;
    }
    print_hits(ctx, &r.hits);
}

/// Dictionary hits in the 001 format: form lines, then entries grouped under a rule per
/// dictionary.
pub fn print_hits(ctx: &Ctx, hits: &[EntryHit]) {
    let out = &ctx.out;
    // "книгами → книга  (instrumental plural)" for every lemma reached via a form.
    let mut shown = Vec::new();
    for h in hits {
        if let MatchKind::Form { form, tags } = &h.matched {
            let line = match tags {
                Some(t) => format!("{form} → {}  ({t})", out.bold(&h.entry.headword)),
                None => format!("{form} → {}", out.bold(&h.entry.headword)),
            };
            if !shown.contains(&line) {
                crate::outln!("{line}");
                shown.push(line);
            }
        }
    }

    let mut current: Option<&str> = None;
    for h in hits {
        if current != Some(h.dict_id.as_str()) {
            let title = format!("── {} ", h.dict_name);
            let pad = RULE_WIDTH
                .saturating_sub(super::display_width(&title))
                .max(3);
            crate::outln!("{}", out.dim(&format!("{title}{}", "─".repeat(pad))));
            current = Some(&h.dict_id);
        }
        let text = entry_to_text(&h.entry);
        let (head, body) = text.split_once('\n').unwrap_or((&text, ""));
        crate::outln!("{}", out.accent(head));
        crate::out!("{body}");
    }
}

pub fn run_suggest(ctx: &Ctx, args: &SuggestArgs) -> CliResult {
    if args.prefix.trim().is_empty() {
        return Err(CliError::Usage("prefix must not be empty".into()));
    }
    let db = ctx.db()?;
    let dicts = registry::open_enabled(&db, &ctx.paths, &[])?;
    let words = lookup::suggest(&dicts, &args.prefix, args.lang, args.limit)?;
    if ctx.out.json {
        ctx.out.print_json(&serde_json::json!({
            "prefix": args.prefix,
            "suggestions": words,
        }));
    } else {
        for w in &words {
            crate::outln!("{w}");
        }
    }
    Ok(exit::OK)
}
