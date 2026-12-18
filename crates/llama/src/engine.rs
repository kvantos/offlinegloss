//! `LlamaEngine`: loads a GGUF model with llama.cpp and runs generation (research R1, R5,
//! R10).
//!
//! `llama-cpp-2`'s context borrows its model, and this workspace forbids `unsafe`, so the
//! model and context live on a dedicated worker thread; the engine talks to it through
//! channels. Dropping the engine stops the thread and frees all model memory (FR-010).

use std::num::NonZeroU32;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::Instant;

use llama_cpp_2::context::LlamaContext;
use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::model::{LlamaChatMessage, LlamaModel};
use llama_cpp_2::sampling::LlamaSampler;
use llama_cpp_2::token::LlamaToken;
use offlinegloss_core::cancel::CancelFlag;
use offlinegloss_core::llm::{
    GenEnd, GenInput, GenOutcome, GenRequest, LlmEngine, LlmError, ModelInfo, PromptFormat,
    estimate_tokens,
};

use crate::template::ChatTemplate;

/// Prompt tokens decoded per batch; cancellation is checked between batches (R5).
const PROMPT_BATCH: usize = 128;
/// Fixed sampling seed: the same input gives the same output with the same model.
const SEED: u32 = 0x0ff1_9e55;

/// What to load.
#[derive(Debug, Clone)]
pub struct LoadOptions {
    pub path: PathBuf,
    pub model_id: String,
    pub name: String,
    /// Context length in tokens.
    pub n_ctx: u32,
    pub threads: u32,
    /// `lang_tag` for translation-only (encoder-decoder) models.
    pub prompt_format: PromptFormat,
}

enum LoadEvent {
    Progress(f32),
    Loaded(Result<(), LlmError>),
}

enum Event {
    Text(String),
    Done(Result<GenOutcome, LlmError>),
}

enum Job {
    Generate {
        req: GenRequest,
        cancel: CancelFlag,
        events: Sender<Event>,
    },
    Count {
        text: String,
        reply: Sender<usize>,
    },
}

/// llama.cpp's process-wide backend: initialized once, never freed.
fn backend() -> Result<&'static LlamaBackend, LlmError> {
    static BACKEND: OnceLock<Result<LlamaBackend, String>> = OnceLock::new();
    BACKEND
        .get_or_init(|| {
            let mut b = LlamaBackend::init().map_err(|e| e.to_string())?;
            b.void_logs();
            Ok(b)
        })
        .as_ref()
        .map_err(|e| LlmError::Engine(format!("cannot start llama.cpp: {e}")))
}

/// A loaded model. See the module documentation.
pub struct LlamaEngine {
    info: ModelInfo,
    jobs: Mutex<Option<Sender<Job>>>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl LlamaEngine {
    /// Loads the model, reporting progress in 0..=1. Returns [`LlmError::Cancelled`] when
    /// `cancel` is set during loading; the memory is freed before returning (FR-009).
    pub fn load(
        opts: LoadOptions,
        progress: &mut dyn FnMut(f32),
        cancel: &CancelFlag,
    ) -> Result<Self, LlmError> {
        let (load_tx, load_rx) = channel();
        let (job_tx, job_rx) = channel();
        let info = ModelInfo {
            id: opts.model_id.clone(),
            name: opts.name.clone(),
            n_ctx: opts.n_ctx,
            threads: opts.threads,
            prompt_format: opts.prompt_format,
        };
        let cancel_load = cancel.clone();
        let handle = std::thread::Builder::new()
            .name("llama".into())
            .spawn(move || worker(opts, cancel_load, load_tx, job_rx))
            .map_err(|e| LlmError::Engine(format!("cannot start worker thread: {e}")))?;
        loop {
            match load_rx.recv() {
                Ok(LoadEvent::Progress(p)) => progress(p),
                Ok(LoadEvent::Loaded(Ok(()))) => break,
                Ok(LoadEvent::Loaded(Err(e))) => {
                    let _ = handle.join();
                    return Err(e);
                }
                Err(_) => {
                    let _ = handle.join();
                    return Err(LlmError::Engine("the model worker stopped".into()));
                }
            }
        }
        Ok(Self {
            info,
            jobs: Mutex::new(Some(job_tx)),
            worker: Mutex::new(Some(handle)),
        })
    }

    fn send(&self, job: Job) -> Result<(), LlmError> {
        let jobs = self.jobs.lock().expect("jobs lock");
        jobs.as_ref()
            .and_then(|tx| tx.send(job).ok())
            .ok_or_else(|| LlmError::Engine("the model worker stopped".into()))
    }
}

impl Drop for LlamaEngine {
    fn drop(&mut self) {
        // Closing the job channel ends the worker loop, which frees model and context.
        self.jobs.lock().expect("jobs lock").take();
        if let Some(h) = self.worker.lock().expect("worker lock").take() {
            let _ = h.join();
        }
    }
}

impl LlmEngine for LlamaEngine {
    fn model_info(&self) -> &ModelInfo {
        &self.info
    }

    fn count_tokens(&self, text: &str) -> usize {
        let (reply, rx) = channel();
        if self
            .send(Job::Count {
                text: text.to_owned(),
                reply,
            })
            .is_err()
        {
            return estimate_tokens(text);
        }
        rx.recv().unwrap_or_else(|_| estimate_tokens(text))
    }

    fn generate(
        &self,
        req: &GenRequest,
        cancel: &CancelFlag,
        on_text: &mut dyn FnMut(&str),
    ) -> Result<GenOutcome, LlmError> {
        let (events, rx) = channel();
        self.send(Job::Generate {
            req: req.clone(),
            cancel: cancel.clone(),
            events,
        })?;
        loop {
            match rx.recv() {
                Ok(Event::Text(t)) => on_text(&t),
                Ok(Event::Done(r)) => return r,
                Err(_) => return Err(LlmError::Engine("the model worker stopped".into())),
            }
        }
    }
}

/// The worker thread: load, report, then serve jobs until the channel closes.
fn worker(opts: LoadOptions, cancel: CancelFlag, load_tx: Sender<LoadEvent>, jobs: Receiver<Job>) {
    let loaded = load_model(&opts, &cancel, &load_tx);
    let (model, backend) = match loaded {
        Ok(m) => m,
        Err(e) => {
            let _ = load_tx.send(LoadEvent::Loaded(Err(e)));
            return;
        }
    };
    // An encoder-decoder model encodes the whole input in one micro-batch (007 research R1).
    let seq2seq = model
        .meta_val_str("general.architecture")
        .is_ok_and(|a| offlinegloss_core::llm::gguf::ENCODER_DECODER_ARCHS.contains(&a.as_str()));
    let batch = if seq2seq {
        opts.n_ctx
    } else {
        PROMPT_BATCH as u32
    };
    let ctx_params = LlamaContextParams::default()
        .with_n_ctx(NonZeroU32::new(opts.n_ctx))
        .with_n_batch(batch)
        .with_n_ubatch(batch)
        .with_n_threads(opts.threads as i32)
        .with_n_threads_batch(opts.threads as i32);
    let mut ctx = match model.new_context(backend, ctx_params) {
        Ok(c) => c,
        Err(e) => {
            let _ = load_tx.send(LoadEvent::Loaded(Err(LlmError::ModelLoad(format!(
                "cannot create a context of {} tokens: {e}",
                opts.n_ctx
            )))));
            return;
        }
    };
    let template = chat_template(&model);
    let _ = load_tx.send(LoadEvent::Loaded(Ok(())));
    drop(load_tx);
    let mut evaluated: Vec<LlamaToken> = Vec::new();

    for job in jobs {
        match job {
            Job::Count { text, reply } => {
                let n = model.vocab().tokenize(text.as_bytes(), false, false).len();
                let _ = reply.send(n);
            }
            Job::Generate {
                req,
                cancel,
                events,
            } => {
                let r = generate(
                    &model,
                    &mut ctx,
                    template.as_ref(),
                    &req,
                    &cancel,
                    &events,
                    &mut evaluated,
                );
                let _ = events.send(Event::Done(r));
            }
        }
    }
}

fn load_model(
    opts: &LoadOptions,
    cancel: &CancelFlag,
    load_tx: &Sender<LoadEvent>,
) -> Result<(LlamaModel, &'static LlamaBackend), LlmError> {
    let backend = backend()?;
    let tx = load_tx.clone();
    let c = cancel.clone();
    let params = LlamaModelParams::default().with_progress_callback(move |p| {
        let _ = tx.send(LoadEvent::Progress(p));
        !c.is_cancelled()
    });
    match LlamaModel::load_from_file(backend, &opts.path, &params) {
        Ok(m) if cancel.is_cancelled() => {
            drop(m);
            Err(LlmError::Cancelled)
        }
        Ok(m) => Ok((m, backend)),
        Err(_) if cancel.is_cancelled() => Err(LlmError::Cancelled),
        Err(e) => Err(LlmError::ModelLoad(format!("{}: {e}", opts.path.display()))),
    }
}

/// The model's own template rendered with minijinja; `None` = llama.cpp's built-in matcher.
fn chat_template(model: &LlamaModel) -> Option<ChatTemplate> {
    let src = model.meta_val_str("tokenizer.chat_template").ok()?;
    let vocab = model.vocab();
    let piece = |t| String::from_utf8_lossy(&vocab.token_to_piece(t, true, None)).into_owned();
    ChatTemplate::new(&src, &piece(vocab.bos()), &piece(vocab.eos())).ok()
}

fn render_prompt(
    model: &LlamaModel,
    template: Option<&ChatTemplate>,
    req: &GenRequest,
) -> Result<String, LlmError> {
    let messages = match &req.input {
        GenInput::Chat(m) => m,
        GenInput::Seq2Seq(_) => {
            return Err(LlmError::Engine(
                "a translation-only request reached the chat path".into(),
            ));
        }
    };
    if let Some(Ok(p)) = template.map(|t| t.render(messages)) {
        return Ok(p);
    }
    let engine_err = |e: &dyn std::fmt::Display| LlmError::Engine(format!("chat template: {e}"));
    let builtin = model.chat_template(None).map_err(|e| engine_err(&e))?;
    let msgs = messages
        .iter()
        .map(|m| LlamaChatMessage::new(m.role.as_str().into(), m.content.clone()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| engine_err(&e))?;
    model
        .apply_chat_template(&builtin, &msgs, true)
        .map_err(|e| engine_err(&e))
}

fn sampler(model: &LlamaModel, req: &GenRequest) -> Result<LlamaSampler, LlmError> {
    let mut chain = Vec::new();
    if let Some(g) = &req.grammar {
        chain.push(
            LlamaSampler::grammar(model, g, "root")
                .map_err(|e| LlmError::Engine(format!("invalid grammar: {e}")))?,
        );
    }
    if req.temperature <= 0.0 {
        chain.push(LlamaSampler::greedy());
    } else {
        chain.push(LlamaSampler::temp(req.temperature));
        chain.push(LlamaSampler::top_p(req.top_p, 1));
        chain.push(LlamaSampler::dist(SEED));
    }
    Ok(LlamaSampler::chain_simple(chain))
}

/// Emits the longest valid UTF-8 prefix of `buf` (a token may end inside a character).
fn take_utf8(buf: &mut Vec<u8>) -> Option<String> {
    let valid = match std::str::from_utf8(buf) {
        Ok(s) => s.len(),
        Err(e) if e.error_len().is_none() => e.valid_up_to(),
        // Invalid bytes (not just incomplete): replace them.
        Err(_) => {
            let s = String::from_utf8_lossy(buf).into_owned();
            buf.clear();
            return Some(s);
        }
    };
    if valid == 0 {
        return None;
    }
    let rest = buf.split_off(valid);
    let s = String::from_utf8(std::mem::replace(buf, rest)).expect("validated");
    Some(s)
}

/// How many tokens at the start of `prompt` are already in the context after `evaluated`
/// (specs/008-writing-assistant research R5). Whole batches only: the rest is then decoded
/// in the same batches as without reuse, so the results are the same. The last token is
/// always decoded again, because its output is needed.
fn reusable<T: PartialEq>(evaluated: &[T], prompt: &[T]) -> usize {
    let common = evaluated
        .iter()
        .zip(&prompt[..prompt.len().saturating_sub(1)])
        .take_while(|(a, b)| a == b)
        .count();
    common / PROMPT_BATCH * PROMPT_BATCH
}

/// `evaluated`: the prompt tokens the context holds from the last request; empty when that
/// is not known.
fn generate(
    model: &LlamaModel,
    ctx: &mut LlamaContext<'_>,
    template: Option<&ChatTemplate>,
    req: &GenRequest,
    cancel: &CancelFlag,
    events: &Sender<Event>,
    evaluated: &mut Vec<LlamaToken>,
) -> Result<GenOutcome, LlmError> {
    let before = std::mem::take(evaluated);
    if let GenInput::Seq2Seq(text) = &req.input {
        return generate_seq2seq(model, ctx, text, req, cancel, events);
    }
    let start = Instant::now();
    let decode_err = |e: &dyn std::fmt::Display| LlmError::Engine(format!("decode: {e}"));
    let prompt = render_prompt(model, template, req)?;
    let vocab = model.vocab();
    let mut tokens = vocab.tokenize(prompt.as_bytes(), false, true);
    if vocab.should_add_bos() && tokens.first() != Some(&vocab.bos()) {
        tokens.insert(0, vocab.bos());
    }
    let n_ctx = ctx.n_ctx() as usize;
    let (max_tokens, by_context) = answer_budget(tokens.len(), req.max_tokens as usize, n_ctx)?;
    let mut out = GenOutcome {
        text: String::new(),
        end: GenEnd::Stop,
        ttft_ms: 0,
        tokens: 0,
    };

    let mut keep = reusable(&before, &tokens);
    // Models with a recurrent state (Qwen3.5) cannot go back to an earlier place.
    if keep > 0
        && !matches!(
            ctx.clear_kv_cache_seq(Some(0), Some(keep as u32), None),
            Ok(true)
        )
    {
        keep = 0;
    }
    if keep == 0 {
        ctx.clear_kv_cache();
    }
    let mut batch = LlamaBatch::new(PROMPT_BATCH, 1);
    let last = tokens.len() - 1;
    for (b, chunk) in tokens[keep..].chunks(PROMPT_BATCH).enumerate() {
        if cancel.is_cancelled() {
            out.end = GenEnd::Cancelled;
            return Ok(out);
        }
        batch.clear();
        for (k, t) in chunk.iter().enumerate() {
            let i = keep + b * PROMPT_BATCH + k;
            batch
                .add(*t, i as i32, &[0], i == last)
                .map_err(|e| decode_err(&e))?;
        }
        ctx.decode(&mut batch).map_err(|e| decode_err(&e))?;
    }

    let mut sampler = sampler(model, req)?;
    let mut pos = tokens.len() as i32;
    *evaluated = tokens;
    let mut pending = Vec::new();
    loop {
        if cancel.is_cancelled() {
            out.end = GenEnd::Cancelled;
            break;
        }
        let tok = sampler.sample(ctx, batch.n_tokens() - 1);
        if vocab.is_eog(tok) {
            out.end = GenEnd::Stop;
            break;
        }
        if out.tokens as usize >= max_tokens {
            if by_context {
                // The context ended the answer, not the request's limit (010 R7).
                return Err(LlmError::AnswerCut);
            }
            out.end = GenEnd::MaxTokens;
            break;
        }
        if out.tokens == 0 {
            out.ttft_ms = start.elapsed().as_millis() as u64;
        }
        out.tokens += 1;
        pending.extend(vocab.token_to_piece(tok, false, None));
        if let Some(s) = take_utf8(&mut pending) {
            out.text.push_str(&s);
            let _ = events.send(Event::Text(s));
        }
        batch.clear();
        batch
            .add(tok, pos, &[0], true)
            .map_err(|e| decode_err(&e))?;
        pos += 1;
        ctx.decode(&mut batch).map_err(|e| decode_err(&e))?;
    }
    if !pending.is_empty() {
        let s = String::from_utf8_lossy(&pending).into_owned();
        out.text.push_str(&s);
        let _ = events.send(Event::Text(s));
    }
    Ok(out)
}

/// Encoder-decoder generation (MADLAD, 007 research R1): encode the whole input, then
/// decode greedily from the decoder start token until end of generation, streaming tokens.
fn generate_seq2seq(
    model: &LlamaModel,
    ctx: &mut LlamaContext<'_>,
    text: &str,
    req: &GenRequest,
    cancel: &CancelFlag,
    events: &Sender<Event>,
) -> Result<GenOutcome, LlmError> {
    let start = Instant::now();
    let err = |what: &str, e: &dyn std::fmt::Display| LlmError::Engine(format!("{what}: {e}"));
    let vocab = model.vocab();
    let tokens = vocab.tokenize(text.as_bytes(), true, true);
    let n_ctx = ctx.n_ctx() as usize;
    if tokens.is_empty() {
        return Err(LlmError::Engine("nothing to translate".into()));
    }
    // An encoder-decoder model reads the input apart: the answer has the whole context.
    answer_budget(tokens.len(), 0, n_ctx)?;
    let mut out = GenOutcome {
        text: String::new(),
        end: GenEnd::Stop,
        ttft_ms: 0,
        tokens: 0,
    };
    if cancel.is_cancelled() {
        out.end = GenEnd::Cancelled;
        return Ok(out);
    }
    ctx.clear_kv_cache();
    let mut batch = LlamaBatch::new(tokens.len().max(1), 1);
    for (i, t) in tokens.iter().enumerate() {
        batch
            .add(*t, i as i32, &[0], false)
            .map_err(|e| err("encode", &e))?;
    }
    ctx.encode(&mut batch).map_err(|e| err("encode", &e))?;

    let max_tokens = (req.max_tokens as usize).min(n_ctx);
    let mut sampler = LlamaSampler::greedy();
    batch.clear();
    batch
        .add(model.decode_start_token(), 0, &[0], true)
        .map_err(|e| err("decode", &e))?;
    ctx.decode(&mut batch).map_err(|e| err("decode", &e))?;
    let mut pos = 1;
    let mut pending = Vec::new();
    loop {
        if cancel.is_cancelled() {
            out.end = GenEnd::Cancelled;
            break;
        }
        let tok = sampler.sample(ctx, batch.n_tokens() - 1);
        if vocab.is_eog(tok) {
            break;
        }
        if pos as usize + 1 >= n_ctx && (out.tokens as usize) < max_tokens {
            return Err(LlmError::AnswerCut);
        }
        if out.tokens as usize >= max_tokens {
            out.end = GenEnd::MaxTokens;
            break;
        }
        if out.tokens == 0 {
            out.ttft_ms = start.elapsed().as_millis() as u64;
        }
        out.tokens += 1;
        pending.extend(vocab.token_to_piece(tok, false, None));
        if let Some(s) = take_utf8(&mut pending) {
            out.text.push_str(&s);
            let _ = events.send(Event::Text(s));
        }
        batch.clear();
        batch
            .add(tok, pos, &[0], true)
            .map_err(|e| err("decode", &e))?;
        pos += 1;
        ctx.decode(&mut batch).map_err(|e| err("decode", &e))?;
    }
    if !pending.is_empty() {
        let s = String::from_utf8_lossy(&pending).into_owned();
        out.text.push_str(&s);
        let _ = events.send(Event::Text(s));
    }
    Ok(out)
}

/// Tokens the answer may take: `max_tokens`, or what the context leaves, then `true`
/// (reaching it is [`LlmError::AnswerCut`]). A prompt that leaves less than [`MIN_ANSWER`]
/// is [`LlmError::ContextFull`] before anything is generated (specs/010-long-texts R7).
fn answer_budget(
    prompt: usize,
    max_tokens: usize,
    n_ctx: usize,
) -> Result<(usize, bool), LlmError> {
    let left = n_ctx.saturating_sub(prompt);
    if left < MIN_ANSWER {
        return Err(LlmError::ContextFull {
            tokens: prompt,
            n_ctx: n_ctx as u32,
        });
    }
    Ok(if max_tokens <= left {
        (max_tokens, false)
    } else {
        (left, true)
    })
}

/// The smallest answer room a request must leave.
const MIN_ANSWER: usize = 16;

#[cfg(test)]
mod tests {
    use super::{MIN_ANSWER, PROMPT_BATCH, answer_budget, reusable, take_utf8};
    use offlinegloss_core::llm::LlmError;

    /// 010 R7: nothing is shortened without an error.
    #[test]
    fn the_answer_budget_is_checked_before_generating() {
        assert_eq!(answer_budget(1000, 400, 4096).unwrap(), (400, false));
        assert_eq!(answer_budget(3000, 2000, 4096).unwrap(), (1096, true));
        assert_eq!(
            answer_budget(4096 - MIN_ANSWER, 10, 4096).unwrap(),
            (10, false)
        );
        let err = answer_budget(4090, 10, 4096).unwrap_err();
        assert!(
            matches!(
                err,
                LlmError::ContextFull {
                    tokens: 4090,
                    n_ctx: 4096
                }
            ),
            "{err:?}"
        );
        assert_eq!(err.code(), "invalid_input");
        assert!(matches!(
            answer_budget(5000, 0, 4096),
            Err(LlmError::ContextFull { .. })
        ));
    }

    #[test]
    fn only_whole_batches_of_the_common_beginning_are_kept() {
        let b = PROMPT_BATCH;
        let a: Vec<usize> = (0..3 * b).collect();
        assert_eq!(reusable(&[], &a), 0);
        assert_eq!(reusable(&a, &a[..0]), 0);
        // Equal prompts: the last token is decoded again, with its batch.
        assert_eq!(reusable(&a, &a), 2 * b);
        let mut other = a.clone();
        other[2 * b] = 0;
        assert_eq!(reusable(&a, &other), 2 * b);
        other[2 * b - 1] = 0;
        assert_eq!(reusable(&a, &other), b);
        other[0] = 9;
        assert_eq!(reusable(&a, &other), 0);
        // A longer prompt that goes on after the old one.
        let longer: Vec<usize> = (0..4 * b).collect();
        assert_eq!(reusable(&a[..b + 5], &longer), b);
    }

    #[test]
    fn utf8_split_across_tokens() {
        let bytes = "图书".as_bytes();
        let mut buf = bytes[..2].to_vec();
        assert_eq!(take_utf8(&mut buf), None);
        buf.extend(&bytes[2..4]);
        assert_eq!(take_utf8(&mut buf).as_deref(), Some("图"));
        assert_eq!(buf, &bytes[3..4]);
        buf.extend(&bytes[4..]);
        assert_eq!(take_utf8(&mut buf).as_deref(), Some("书"));
        assert!(buf.is_empty());
    }
}
