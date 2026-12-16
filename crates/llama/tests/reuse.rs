//! 008 T037: keeping the common beginning of consecutive prompts changes the time, not the
//! result. Needs a real chat model, so it does not run in CI:
//!
//! ```text
//! OFFLINEGLOSS_TEST_MODEL=model.gguf cargo test --release -p offlinegloss-llama \
//!     --test reuse -- --ignored --nocapture
//! ```

use offlinegloss_core::cancel::CancelFlag;
use offlinegloss_core::llm::{GenOutcome, GenRequest, LlmEngine, PromptFormat};
use offlinegloss_core::write::{Audience, Intent, prompt};
use offlinegloss_llama::engine::{LlamaEngine, LoadOptions};

fn run(e: &LlamaEngine, r: &GenRequest) -> GenOutcome {
    e.generate(r, &CancelFlag::new(), &mut |_| {}).unwrap()
}

#[test]
#[ignore = "needs OFFLINEGLOSS_TEST_MODEL"]
fn reuse_gives_the_same_tokens() {
    let path = std::env::var("OFFLINEGLOSS_TEST_MODEL").expect("OFFLINEGLOSS_TEST_MODEL");
    let engine = LlamaEngine::load(
        LoadOptions {
            path: path.into(),
            model_id: "test".into(),
            name: "test".into(),
            n_ctx: 4096,
            threads: 4,
            prompt_format: PromptFormat::Chat,
        },
        &mut |_| {},
        &CancelFlag::new(),
    )
    .unwrap();
    let set = offlinegloss_core::write::eval::eval_set();
    let long = set.texts.iter().max_by_key(|t| t.text.len()).unwrap();
    let requests = [
        prompt::intent(&long.text),
        prompt::parts(Intent::Request, &long.text),
        prompt::tone(Audience::Manager, &long.text),
        prompt::parts(Intent::Request, &long.text),
    ];
    let one_after_another: Vec<_> = requests.iter().map(|r| run(&engine, r)).collect();
    let other = prompt::grammar(&["We go home."]);
    for (r, with) in requests.iter().zip(&one_after_another) {
        // Another prompt in between: nothing can be kept.
        run(&engine, &other);
        let without = run(&engine, r);
        println!(
            "first token after {} ms, without reuse {} ms",
            with.ttft_ms, without.ttft_ms
        );
        assert_eq!(with.text, without.text);
        assert_eq!((with.tokens, with.end), (without.tokens, without.end));
    }
}
