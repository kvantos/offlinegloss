//! `explain` (specs/002-local-llm contracts/cli.md `explain`).

use std::io::{IsTerminal, Write};
use std::time::Duration;

use clap::Args;
use indicatif::{ProgressBar, ProgressStyle};
use offlinegloss_core::dict::registry;
use offlinegloss_core::dict::{LookupQuery, lookup};
use offlinegloss_core::lang::Lang;
use offlinegloss_core::llm::explain::{self, ExplainRequest, Explanation, ExplanationBody};
use offlinegloss_core::llm::prompt::PROMPT_VERSION;
use offlinegloss_core::llm::{LlmError, service};
use offlinegloss_core::userdata::ai_history::{AiKind, NewAiItem};

use super::Ctx;
use super::lookup::print_hits;
use crate::engine::{self, EngineArgs, Interrupt};
use crate::output::{CliError, CliResult, exit};

fn parse_lang(s: &str) -> Result<Lang, String> {
    s.parse()
}

#[derive(Debug, Args)]
pub struct ExplainArgs {
    /// Word or short phrase
    pub word: String,
    /// Sentence the word appeared in
    #[arg(long, value_name = "SENTENCE")]
    pub context: Option<String>,
    /// Explanation language (default: explain.lang)
    #[arg(long, value_parser = parse_lang, value_name = "zh|en|ru")]
    pub lang: Option<Lang>,
    /// Language of the word (default: detected)
    #[arg(long, value_parser = parse_lang, value_name = "zh|en|ru")]
    pub from: Option<Lang>,
    #[command(flatten)]
    pub engine: EngineArgs,
}

pub fn run(ctx: &Ctx, args: &ExplainArgs) -> CliResult {
    let (word, context) = explain::validate(&args.word, args.context.as_deref())?;
    let req = ExplainRequest {
        word: word.clone(),
        context,
        lang: args.lang.unwrap_or(ctx.settings.explain.lang),
        from: args.from,
    };

    // 1. Dictionary entries first, before any model is loaded (FR-018).
    let db = ctx.db()?;
    let dicts = registry::open_enabled(&db, &ctx.paths, &[])?;
    let found = lookup::lookup(
        &dicts,
        &LookupQuery {
            lang: args.from,
            ..LookupQuery::new(word.clone())
        },
    )?;
    let hits = explain::dictionary_hits(&found.hits);
    let word_lang = explain::word_lang(&word, args.from, &hits)?;
    if !ctx.out.json {
        if hits.is_empty() {
            crate::outln!("Not in installed dictionaries.");
        } else {
            print_hits(ctx, &hits);
        }
        let _ = std::io::stdout().flush();
    }

    // 2. The model's explanation.
    let interrupt = Interrupt::install(true);
    let choice = engine::choose_explain(ctx, &args.engine, Some(word_lang))?;
    let model = &choice.model;
    let engine = engine::load(ctx, &args.engine, model, &interrupt.cancel)?;
    if !ctx.out.json {
        crate::outln!(
            "{}",
            ctx.out.dim(&format!(
                "── AI explanation ({}{}) ──",
                model.id,
                engine::reason_suffix(&choice)
            ))
        );
    }
    let spinner = Spinner::start(ctx);
    let result = service::explain(engine.as_ref(), &req, &hits, &interrupt.cancel);
    spinner.stop();
    match result {
        Ok(x) => {
            let result = serde_json::to_string(&x).expect("explanation serializes");
            super::history::record_ai(
                ctx,
                &NewAiItem {
                    kind: AiKind::Explain,
                    input: &x.word,
                    context: x.context.as_deref(),
                    source_lang: x.from.as_str(),
                    target_lang: x.lang.as_str(),
                    result: &result,
                    model_id: &x.model_id,
                    prompt_version: PROMPT_VERSION,
                },
            );
            if ctx.out.json {
                let mut v = serde_json::to_value(&x).expect("explanation serializes");
                v["model_reason"] = choice.reason.as_str().into();
                ctx.out.print_json(&v);
            } else {
                print_explanation(ctx, &x);
            }
            Ok(exit::OK)
        }
        Err(LlmError::Cancelled) if !ctx.out.json => {
            eprintln!("[cancelled]");
            Ok(exit::CANCELLED)
        }
        Err(e) => Err(CliError::from(e)),
    }
}

pub(crate) fn print_explanation(ctx: &Ctx, x: &Explanation) {
    let out = &ctx.out;
    match &x.body {
        ExplanationBody::Structured(s) => {
            let mut head = format!("{}  ({})", out.bold(&s.lemma), s.pos);
            if let Some(p) = &s.pronunciation {
                if p.starts_with(['[', '/']) {
                    head.push_str(&format!("  {p}"));
                } else {
                    head.push_str(&format!("  [{p}]"));
                }
            }
            crate::outln!("{}", out.accent(&head));
            if let Some(m) = &s.meaning_in_context {
                crate::outln!("In this sentence: {m}");
            }
            crate::outln!("Senses:");
            for (i, sense) in s.senses.iter().enumerate() {
                crate::outln!("  {}. {sense}", i + 1);
            }
            if !s.examples.is_empty() {
                crate::outln!("Examples:");
                for e in &s.examples {
                    crate::outln!("  {} — {}", e.source, e.translation);
                }
            }
            if let Some(n) = &s.notes {
                crate::outln!("Notes: {n}");
            }
        }
        ExplanationBody::Unstructured { text } => {
            crate::outln!("{}", out.dim("(unstructured answer)"));
            crate::outln!("{text}");
        }
    }
    if !x.backed_by_dictionary {
        crate::outln!("{}", out.dim("(not backed by a dictionary)"));
    }
}

/// Spinner on stderr while the explanation is generated (terminals only).
struct Spinner(Option<ProgressBar>);

impl Spinner {
    fn start(ctx: &Ctx) -> Self {
        if ctx.out.json || !std::io::stderr().is_terminal() {
            return Self(None);
        }
        let b = ProgressBar::new_spinner();
        b.set_style(
            ProgressStyle::with_template("{spinner} {msg} {elapsed}").expect("valid template"),
        );
        b.set_message("Explaining…");
        b.enable_steady_tick(Duration::from_millis(120));
        Self(Some(b))
    }

    fn stop(&self) {
        if let Some(b) = &self.0 {
            b.finish_and_clear();
        }
    }
}
