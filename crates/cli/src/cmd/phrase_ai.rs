//! `phrase --ai`: the model part (specs/009-phrase-finder US3; contracts/cli.md). The offline
//! results are shown first and stay whatever happens to the model part (FR-012).

use offlinegloss_core::api::{LoadState, StreamEvent};
use offlinegloss_core::phrase::{Kind, PhraseModelResult, PhraseQuery, PhraseResult, checks};
use offlinegloss_core::write::{ModelError, ModelRun};

use super::Ctx;
use super::phrase::{PhraseArgs, notes, print};
use crate::engine::{self, Interrupt, LoadView, Selected, Spinner};
use crate::output::{CliError, CliResult, exit};

/// `shown`: the offline results are already on the terminal.
pub fn run(
    ctx: &Ctx,
    args: &PhraseArgs,
    q: &PhraseQuery,
    mut result: PhraseResult,
    shown: bool,
) -> CliResult {
    if !ctx.out.json && !shown {
        notes(&result);
        print(ctx, &result);
        if result.count() == 0 {
            crate::errln!("Nothing found offline.");
        }
    }
    let outcome = offlinegloss_core::phrase::validate_model_query(q)
        .map_err(CliError::from)
        .and_then(|()| {
            let backend = engine::select(ctx, &args.engine, &args.remote)?;
            let interrupt = Interrupt::install(true);
            ask(ctx, &backend, &interrupt, q)
        });
    if ctx.out.json {
        let code = match outcome {
            Ok(m) => {
                add(&mut result, m);
                exit::OK
            }
            Err(e) => {
                result.model = Some(ModelRun {
                    id: args.engine.model.clone().unwrap_or_default(),
                    reason: String::new(),
                    notes: Vec::new(),
                    ms: 0,
                    error: Some(ModelError {
                        code: e.code().to_owned(),
                        message: e.message(),
                    }),
                });
                e.exit_code()
            }
        };
        ctx.out.print_json(&result);
        return Ok(code);
    }
    match outcome {
        Ok(m) => {
            let mut added = PhraseResult::empty(&result.query);
            added.groups = m.groups.clone();
            add(&mut result, m);
            for s in &result.skipped {
                if s.reason == checks::NO_ENGLISH_DICTIONARY {
                    crate::errln!("note: nothing could be confirmed: {}", s.reason);
                }
            }
            if added.groups.is_empty() {
                crate::errln!("The model found nothing that passed the checks.");
                return Ok(exit::OK);
            }
            if result.count() > added.count() {
                crate::outln!();
            }
            print(ctx, &added);
            crate::errln!();
            if q.sentence.is_some() {
                crate::errln!(
                    "AI results can be wrong; only replacements that change nothing else in the sentence are shown."
                );
                return Ok(exit::OK);
            }
            crate::errln!(
                "AI results can be wrong; \"not confirmed\" means no installed dictionary lists it."
            );
            if q.wants(Kind::Saying) {
                crate::errln!("Sayings are shown only when a dictionary lists them.");
            }
            Ok(exit::OK)
        }
        Err(e) if e.code() == "cancelled" => {
            crate::errln!("[cancelled]");
            Ok(exit::CANCELLED)
        }
        Err(e) => Err(e),
    }
}

fn add(result: &mut PhraseResult, m: PhraseModelResult) {
    result.groups.extend(m.groups);
    result.skipped.extend(m.skipped);
    result.model = Some(m.model);
    result.sort_groups();
}

/// Asks the model, with its loading progress and a spinner on the terminal.
fn ask(
    ctx: &Ctx,
    backend: &Selected,
    interrupt: &Interrupt,
    q: &PhraseQuery,
) -> CliResult<PhraseModelResult> {
    let at = backend.at();
    let remote = backend.server().is_some();
    let mut view = LoadView::new(ctx);
    let mut spinner: Option<Spinner> = None;
    let result = backend
        .backend()
        .phrase_model(q, &interrupt.cancel, &mut |ev| {
            view.on_event(&ev);
            if let StreamEvent::Meta(m) = &ev {
                engine::print_notes(&m.notes);
                if !ctx.out.json {
                    crate::errln!("Asking {}{at} … (Ctrl-C to stop)", m.model);
                }
            }
            let ready = match &ev {
                StreamEvent::Status(s) => s.state == LoadState::Loaded,
                StreamEvent::Meta(_) => remote,
                _ => true,
            };
            if ready && spinner.is_none() {
                spinner = Some(Spinner::start(ctx, "Finding phrases…"));
            }
        });
    view.finish();
    if let Some(s) = &spinner {
        s.stop();
    }
    Ok(result?)
}
