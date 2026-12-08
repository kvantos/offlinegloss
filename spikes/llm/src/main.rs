//! Spike for specs/002-local-llm/research.md: loads a GGUF model with llama-cpp-2 and measures
//! load time, time to first token, generation speed, peak memory, cancellation latency,
//! translation language correctness (6 directions) and grammar-constrained JSON explanations.
//!
//! Usage: llm-spike <model.gguf> [--threads N] [--ctx N] [--quick]
//! Prints one JSON object per measured item to stdout and a summary to stderr.

use std::io::Write;
use std::num::NonZeroU32;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow};
use llama_cpp_2::context::LlamaContext;
use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::model::{LlamaChatMessage, LlamaModel};
use llama_cpp_2::sampling::LlamaSampler;
use serde_json::json;

const SENTENCES: &[(&str, &str)] = &[
    ("ru", "Я читаю книгу в библиотеке."),
    ("ru", "Завтра будет дождь, поэтому возьми с собой зонт."),
    ("zh", "我每天早上喝一杯咖啡。"),
    ("zh", "这个问题比我想的更复杂。"),
    ("en", "The library closes at eight on weekends."),
    ("en", "She has been learning Chinese for three years."),
];

/// (word, language, context sentence, dictionary reference given to the model)
const WORDS: &[(&str, &str, &str, &str)] = &[
    ("книгами", "ru", "Он пришёл домой с книгами.", "книга (noun): 1. book 2. register, ledger. книгами = instrumental plural"),
    ("打算", "zh", "我打算明年去北京。", "打算 dǎsuàn (verb): 1. to plan, to intend 2. (noun) plan, intention"),
    ("reluctant", "en", "He was reluctant to leave the party.", "reluctant (adjective): 1. not wanting to do something; unwilling"),
];

const EXPLAIN_GRAMMAR: &str = r#"
root ::= "{" ws "\"lemma\":" ws str "," ws "\"pos\":" ws str "," ws "\"pronunciation\":" ws str "," ws "\"meaning_in_context\":" ws str "," ws "\"senses\":" ws strs "," ws "\"examples\":" ws exs "," ws "\"notes\":" ws str ws "}"
strs ::= "[" ws str (ws "," ws str){0,5} ws "]"
exs ::= "[" ws ex (ws "," ws ex){0,2} ws "]"
ex ::= "{" ws "\"source\":" ws str "," ws "\"translation\":" ws str ws "}"
str ::= "\"" ([^"\\\x7F\x00-\x1F] | "\\" (["\\/bfnrt] | "u" [0-9a-fA-F]{4})){0,300} "\""
ws ::= [ \t\n]{0,4}
"#;

fn lang_name(l: &str) -> &'static str {
    match l {
        "ru" => "Russian",
        "zh" => "Simplified Chinese",
        _ => "English",
    }
}

/// Fraction-based script check of the output: is it in `lang`?
fn in_language(text: &str, lang: &str) -> bool {
    let (mut han, mut cyr, mut lat) = (0usize, 0usize, 0usize);
    for c in text.chars() {
        match c {
            '\u{4e00}'..='\u{9fff}' | '\u{3400}'..='\u{4dbf}' => han += 1,
            '\u{0400}'..='\u{04ff}' => cyr += 1,
            'a'..='z' | 'A'..='Z' => lat += 1,
            _ => {}
        }
    }
    let total = (han + cyr + lat).max(1) as f64;
    match lang {
        "zh" => han as f64 / total > 0.7,
        "ru" => cyr as f64 / total > 0.8,
        _ => lat as f64 / total > 0.9,
    }
}

fn peak_rss_mb() -> f64 {
    let s = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    s.lines()
        .find(|l| l.starts_with("VmHWM:"))
        .and_then(|l| l.split_whitespace().nth(1)?.parse::<f64>().ok())
        .map_or(0.0, |kb| kb / 1024.0)
}

struct Gen {
    text: String,
    prompt_tokens: usize,
    gen_tokens: usize,
    ttft: Duration,
    total: Duration,
    cancelled_after: Option<Duration>,
}

struct Runner<'a> {
    model: &'a LlamaModel,
    ctx: LlamaContext<'a>,
    template: llama_cpp_2::model::LlamaChatTemplate,
    /// The GGUF's own Jinja chat template, rendered with minijinja.
    jinja: String,
    bos: String,
    think_tags: bool,
}

/// Renders the model's own chat template (HF Jinja) with Python-compatible methods.
fn render_jinja(tmpl: &str, bos: &str, system: &str, user: &str) -> Result<String> {
    let mut env = minijinja::Environment::new();
    minijinja_contrib::add_to_environment(&mut env);
    env.set_unknown_method_callback(minijinja_contrib::pycompat::unknown_method_callback);
    env.add_function("raise_exception", |m: String| -> Result<String, minijinja::Error> {
        Err(minijinja::Error::new(minijinja::ErrorKind::InvalidOperation, m))
    });
    env.add_template("chat", tmpl)?;
    let msgs = minijinja::context! {
        messages => vec![
            minijinja::context!{ role => "system", content => system },
            minijinja::context!{ role => "user", content => user },
        ],
        add_generation_prompt => true,
        enable_thinking => false,
        bos_token => bos,
        eos_token => "",
    };
    Ok(env.get_template("chat")?.render(msgs)?)
}

impl Runner<'_> {
    fn prompt(&self, system: &str, user: &str) -> Result<String> {
        let msgs = vec![
            LlamaChatMessage::new("system".into(), system.into())?,
            LlamaChatMessage::new("user".into(), user.into())?,
        ];
        let mut p = match render_jinja(&self.jinja, &self.bos, system, user) {
            Ok(p) => p,
            Err(e) => {
                eprintln!("jinja failed ({e:#}), using llama.cpp built-in template");
                self.model.apply_chat_template(&self.template, &msgs, true)?
            }
        };
        // Qwen3-style templates: an empty think block disables "thinking".
        if self.think_tags && !p.ends_with("</think>\n\n") {
            p.push_str("<think>\n\n</think>\n\n");
        }
        Ok(p)
    }

    fn generate(
        &mut self,
        prompt: &str,
        sampler: &mut LlamaSampler,
        max_tokens: usize,
        cancel: Option<(usize, &AtomicBool)>,
    ) -> Result<Gen> {
        let vocab = self.model.vocab();
        let mut tokens = vocab.tokenize(prompt.as_bytes(), false, true);
        if vocab.should_add_bos() && tokens.first() != Some(&vocab.bos()) {
            tokens.insert(0, vocab.bos());
        }
        self.ctx.clear_kv_cache();
        let start = Instant::now();
        let mut batch = LlamaBatch::new(tokens.len().max(512), 1);
        let last = tokens.len() - 1;
        for (i, t) in tokens.iter().enumerate() {
            batch.add(*t, i as i32, &[0], i == last)?;
        }
        self.ctx.decode(&mut batch).context("prompt decode")?;
        let mut pos = tokens.len() as i32;
        let mut out = Vec::new();
        let mut ttft = None;
        let mut n = 0;
        let mut cancelled_after = None;
        let mut cancel_set_at = None;
        loop {
            if let Some((after, flag)) = cancel {
                if n == after && cancel_set_at.is_none() {
                    flag.store(true, Ordering::SeqCst);
                    cancel_set_at = Some(Instant::now());
                }
                if flag.load(Ordering::SeqCst) {
                    cancelled_after = cancel_set_at.map(|t| t.elapsed());
                    break;
                }
            }
            let tok = sampler.sample(&self.ctx, batch.n_tokens() - 1);
            if vocab.is_eog(tok) || n >= max_tokens {
                break;
            }
            ttft.get_or_insert_with(|| start.elapsed());
            out.extend(vocab.token_to_piece(tok, false, None));
            n += 1;
            batch.clear();
            batch.add(tok, pos, &[0], true)?;
            pos += 1;
            self.ctx.decode(&mut batch).context("decode")?;
        }
        Ok(Gen {
            text: String::from_utf8_lossy(&out).trim().to_string(),
            prompt_tokens: tokens.len(),
            gen_tokens: n,
            ttft: ttft.unwrap_or_default(),
            total: start.elapsed(),
            cancelled_after,
        })
    }
}

fn strip_think(s: &str) -> String {
    match (s.find("<think>"), s.find("</think>")) {
        (_, Some(e)) => s[e + "</think>".len()..].trim().to_string(),
        _ => s.to_string(),
    }
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let path = args.get(1).ok_or_else(|| anyhow!("usage: llm-spike <model.gguf> [--threads N] [--ctx N] [--quick]"))?;
    let flag = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).and_then(|v| v.parse::<u32>().ok());
    let threads = flag("--threads").unwrap_or(4) as i32;
    let n_ctx = flag("--ctx").unwrap_or(4096);
    let quick = args.iter().any(|a| a == "--quick");
    let name = std::path::Path::new(path).file_name().unwrap().to_string_lossy().to_string();
    let emit = |v: serde_json::Value| {
        let mut o = std::io::stdout().lock();
        writeln!(o, "{v}").ok();
    };

    let mut backend = LlamaBackend::init()?;
    backend.void_logs();

    // 1. Load cancellation: abort at 30% progress.
    let t = Instant::now();
    let p = LlamaModelParams::default().with_progress_callback(|f| f < 0.3);
    let r = LlamaModel::load_from_file(&backend, path, &p);
    emit(json!({"model": name, "item": "load_cancel", "cancelled": r.is_err(), "ms": t.elapsed().as_millis()}));
    drop(r);

    // 2. Real load.
    let t = Instant::now();
    let model = LlamaModel::load_from_file(&backend, path, &LlamaModelParams::default())?;
    let load_ms = t.elapsed().as_millis();
    let ctx = model.new_context(
        &backend,
        LlamaContextParams::default()
            .with_n_ctx(NonZeroU32::new(n_ctx))
            .with_n_threads(threads)
            .with_n_threads_batch(threads),
    )?;
    let tmpl_text = model.meta_val_str("tokenizer.chat_template").unwrap_or_default();
    let template = model.chat_template(None).map_err(|e| anyhow!("chat template: {e}"))?;
    emit(json!({"model": name, "item": "load", "ms": load_ms, "file_mb": model.size() / 1_048_576,
        "params_m": model.n_params() / 1_000_000, "n_ctx": n_ctx, "threads": threads,
        "rss_after_load_mb": peak_rss_mb()}));
    let vocab = model.vocab();
    let bos = String::from_utf8_lossy(&vocab.token_to_piece(vocab.bos(), true, None)).to_string();
    let mut r = Runner { model: &model, ctx, template, jinja: tmpl_text.clone(), bos, think_tags: tmpl_text.contains("<think>") };
    if args.iter().any(|a| a == "--show-prompt") {
        eprintln!("{}", r.prompt("SYS", "USER")?);
    }

    // 3. Translation, all six directions.
    let mut ok = 0;
    let mut total = 0;
    let mut tps = Vec::new();
    let mut ttfts = Vec::new();
    let sents: &[(&str, &str)] = if quick { &SENTENCES[..2] } else { SENTENCES };
    for (src, text) in sents {
        for tgt in ["ru", "zh", "en"] {
            if tgt == *src {
                continue;
            }
            let system = format!(
                "You are a professional translator. Translate the user's text from {} to {}. \
                 Output only the translation, nothing else. Keep line breaks.",
                lang_name(src),
                lang_name(tgt)
            );
            let prompt = r.prompt(&system, text)?;
            let mut s = LlamaSampler::chain_simple([LlamaSampler::temp(0.2), LlamaSampler::top_p(0.9, 1), LlamaSampler::dist(42)]);
            let g = r.generate(&prompt, &mut s, 256, None)?;
            let out = strip_think(&g.text);
            let good = in_language(&out, tgt);
            total += 1;
            ok += good as usize;
            let gen_s = (g.total - g.ttft).as_secs_f64();
            if g.gen_tokens > 1 && gen_s > 0.0 {
                tps.push((g.gen_tokens - 1) as f64 / gen_s);
            }
            ttfts.push(g.ttft.as_millis());
            emit(json!({"model": name, "item": "translate", "dir": format!("{src}>{tgt}"), "input": text,
                "output": out, "in_target_lang": good, "prompt_tokens": g.prompt_tokens, "gen_tokens": g.gen_tokens,
                "ttft_ms": g.ttft.as_millis(), "total_ms": g.total.as_millis()}));
        }
    }

    // 4. Cancellation latency during generation.
    let flag = Arc::new(AtomicBool::new(false));
    let prompt = r.prompt("Write a long story.", "Tell me a long story about a library, in English.")?;
    let mut s = LlamaSampler::chain_simple([LlamaSampler::temp(0.7), LlamaSampler::dist(1)]);
    let g = r.generate(&prompt, &mut s, 400, Some((20, &flag)))?;
    emit(json!({"model": name, "item": "cancel", "tokens_before_stop": g.gen_tokens,
        "stop_latency_ms": g.cancelled_after.map(|d| d.as_secs_f64() * 1000.0)}));

    // 5. Explanations with a JSON grammar.
    let mut structured = 0;
    let words: &[_] = if quick { &WORDS[..1] } else { WORDS };
    for (word, lang, context, dict) in words {
        let system = "You are a language tutor. Explain the word for an English-speaking learner. \
             Base your answer on the dictionary entry given. Answer in English, as JSON with the keys \
             lemma, pos, pronunciation, meaning_in_context, senses, examples (each with source and \
             translation), notes.";
        let user = format!("Word ({}): {word}\nSentence: {context}\nDictionary entry: {dict}", lang_name(lang));
        let prompt = r.prompt(system, &user)?;
        let mut s = LlamaSampler::chain_simple([
            LlamaSampler::grammar(&model, EXPLAIN_GRAMMAR, "root").map_err(|e| anyhow!("grammar: {e}"))?,
            LlamaSampler::temp(0.2),
            LlamaSampler::dist(7),
        ]);
        let g = r.generate(&prompt, &mut s, 700, None)?;
        let parsed = serde_json::from_str::<serde_json::Value>(&g.text);
        structured += parsed.is_ok() as usize;
        emit(json!({"model": name, "item": "explain", "word": word, "valid_json": parsed.is_ok(),
            "output": parsed.unwrap_or(serde_json::Value::String(g.text)), "gen_tokens": g.gen_tokens,
            "ttft_ms": g.ttft.as_millis(), "total_ms": g.total.as_millis()}));
    }

    tps.sort_by(|a, b| a.partial_cmp(b).unwrap());
    ttfts.sort();
    let med = |v: &[f64]| v.get(v.len() / 2).copied().unwrap_or(0.0);
    let summary = json!({"model": name, "item": "summary", "translate_in_target_lang": format!("{ok}/{total}"),
        "explain_valid_json": format!("{structured}/{}", words.len()),
        "gen_tokens_per_s_median": (med(&tps) * 10.0).round() / 10.0,
        "ttft_ms_median": ttfts.get(ttfts.len() / 2), "load_ms": load_ms, "peak_rss_mb": peak_rss_mb().round()});
    eprintln!("{summary}");
    emit(summary);
    Ok(())
}
