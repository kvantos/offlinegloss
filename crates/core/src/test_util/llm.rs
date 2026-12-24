//! LLM test helpers (specs/002-local-llm research R13): synthetic GGUF files and the
//! scripted engine.

use std::io::Write;
use std::path::Path;

/// A metadata value of a synthetic GGUF file.
#[derive(Debug, Clone)]
pub enum GgufMeta {
    U32(u32),
    Str(String),
    U32Array(Vec<u32>),
    BoolArray(Vec<bool>),
    StrArray(Vec<String>),
}

/// Builder for small GGUF files with real header structure and zero-filled tensor data.
#[derive(Debug, Clone)]
pub struct TestGguf {
    pub version: u32,
    pub kv: Vec<(String, GgufMeta)>,
    /// (name, dimensions, ggml type)
    pub tensors: Vec<(String, Vec<u64>, u32)>,
}

/// A tiny chat template in the ChatML style.
pub const CHATML_TEMPLATE: &str = "{% for m in messages %}<|im_start|>{{ m.role }}\n\
{{ m.content }}<|im_end|>\n{% endfor %}{% if add_generation_prompt %}<|im_start|>assistant\n\
{% endif %}";

impl TestGguf {
    /// A Qwen3.5-like model: 8 layers, full attention every 4th, 2 KV heads of 64+64.
    pub fn qwen35(name: &str) -> Self {
        let s = |v: &str| GgufMeta::Str(v.to_owned());
        Self {
            version: 3,
            kv: vec![
                ("general.architecture".into(), s("qwen35")),
                ("general.name".into(), s(name)),
                ("qwen35.block_count".into(), GgufMeta::U32(8)),
                ("qwen35.context_length".into(), GgufMeta::U32(32768)),
                ("qwen35.embedding_length".into(), GgufMeta::U32(512)),
                ("qwen35.attention.head_count".into(), GgufMeta::U32(8)),
                ("qwen35.attention.head_count_kv".into(), GgufMeta::U32(2)),
                ("qwen35.attention.key_length".into(), GgufMeta::U32(64)),
                ("qwen35.attention.value_length".into(), GgufMeta::U32(64)),
                ("qwen35.full_attention_interval".into(), GgufMeta::U32(4)),
                (
                    "tokenizer.ggml.tokens".into(),
                    GgufMeta::StrArray(vec!["<a>".into(), "b".into(), "c".into()]),
                ),
                ("tokenizer.chat_template".into(), s(CHATML_TEMPLATE)),
            ],
            // F32 4096 elements + Q4_K 2 blocks of 256.
            tensors: vec![
                ("token_embd.weight".into(), vec![64, 64], 0),
                ("blk.0.attn_q.weight".into(), vec![512], 12),
            ],
        }
    }

    /// A MADLAD-400-like translation-only model: `t5`, `<2xx>` language tokens, no chat
    /// template (specs/007-model-choices research R1).
    pub fn madlad(name: &str) -> Self {
        let mut g = Self::qwen35(name);
        g.kv.retain(|(k, _)| !k.starts_with("qwen35.") && k != "tokenizer.chat_template");
        g.set("general.architecture", GgufMeta::Str("t5".into()));
        for (k, v) in [
            ("block_count", 4),
            ("context_length", 512),
            ("embedding_length", 256),
            ("attention.head_count", 4),
            ("attention.key_length", 64),
            ("attention.value_length", 64),
            ("decoder_start_token_id", 0),
        ] {
            g.set(&format!("t5.{k}"), GgufMeta::U32(v));
        }
        g.set(
            "tokenizer.ggml.tokens",
            GgufMeta::StrArray(
                [
                    "<pad>",
                    "</s>",
                    "<unk>",
                    "<2en>",
                    "<2ru>",
                    "<2zh>",
                    "<2zh_Latn>",
                    "▁a",
                ]
                .map(String::from)
                .to_vec(),
            ),
        );
        g
    }

    /// A Gemma-4-like model: 10 layers, 4 shared, sliding window except every 5th.
    pub fn gemma4(name: &str) -> Self {
        let mut g = Self::qwen35(name);
        g.kv.retain(|(k, _)| !k.starts_with("qwen35."));
        g.set("general.architecture", GgufMeta::Str("gemma4".into()));
        for (k, v) in [
            ("block_count", 10),
            ("context_length", 131072),
            ("embedding_length", 512),
            ("attention.head_count", 8),
            ("attention.head_count_kv", 1),
            ("attention.key_length", 512),
            ("attention.value_length", 512),
            ("attention.shared_kv_layers", 4),
        ] {
            g.set(&format!("gemma4.{k}"), GgufMeta::U32(v));
        }
        g.set(
            "gemma4.attention.sliding_window_pattern",
            GgufMeta::BoolArray((0..10).map(|i| i % 5 != 4).collect()),
        );
        g
    }

    pub fn set(&mut self, key: &str, value: GgufMeta) -> &mut Self {
        match self.kv.iter_mut().find(|(k, _)| k == key) {
            Some((_, v)) => *v = value,
            None => self.kv.push((key.to_owned(), value)),
        }
        self
    }

    pub fn remove(&mut self, key: &str) -> &mut Self {
        self.kv.retain(|(k, _)| k != key);
        self
    }

    /// Writes the file; returns its size.
    pub fn write(&self, path: &Path) -> u64 {
        fn string(out: &mut Vec<u8>, s: &str) {
            out.extend((s.len() as u64).to_le_bytes());
            out.extend(s.as_bytes());
        }
        let mut out = Vec::new();
        out.extend(b"GGUF");
        out.extend(self.version.to_le_bytes());
        out.extend((self.tensors.len() as u64).to_le_bytes());
        out.extend((self.kv.len() as u64).to_le_bytes());
        for (k, v) in &self.kv {
            string(&mut out, k);
            match v {
                GgufMeta::U32(n) => {
                    out.extend(4u32.to_le_bytes());
                    out.extend(n.to_le_bytes());
                }
                GgufMeta::Str(s) => {
                    out.extend(8u32.to_le_bytes());
                    string(&mut out, s);
                }
                GgufMeta::U32Array(a) => {
                    out.extend(9u32.to_le_bytes());
                    out.extend(4u32.to_le_bytes());
                    out.extend((a.len() as u64).to_le_bytes());
                    a.iter().for_each(|n| out.extend(n.to_le_bytes()));
                }
                GgufMeta::BoolArray(a) => {
                    out.extend(9u32.to_le_bytes());
                    out.extend(7u32.to_le_bytes());
                    out.extend((a.len() as u64).to_le_bytes());
                    a.iter().for_each(|b| out.push(u8::from(*b)));
                }
                GgufMeta::StrArray(a) => {
                    out.extend(9u32.to_le_bytes());
                    out.extend(8u32.to_le_bytes());
                    out.extend((a.len() as u64).to_le_bytes());
                    a.iter().for_each(|s| string(&mut out, s));
                }
            }
        }
        let mut offset = 0u64;
        for (name, dims, ty) in &self.tensors {
            string(&mut out, name);
            out.extend((dims.len() as u32).to_le_bytes());
            dims.iter().for_each(|d| out.extend(d.to_le_bytes()));
            out.extend(ty.to_le_bytes());
            out.extend(offset.to_le_bytes());
            let elems: u64 = dims.iter().product();
            let bytes = match ty {
                0 => elems * 4,
                12 => elems.div_ceil(256) * 144,
                _ => elems,
            };
            offset += bytes.div_ceil(32) * 32;
        }
        while out.len() % 32 != 0 {
            out.push(0);
        }
        out.resize(out.len() + offset as usize, 0);
        let mut f = std::fs::File::create(path).expect("create gguf");
        f.write_all(&out).expect("write gguf");
        out.len() as u64
    }
}

// ------------------------------------------------------------------ scripted engine

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::cancel::CancelFlag;
use crate::llm::{
    GenEnd, GenInput, GenOutcome, GenRequest, LlmEngine, LlmError, ModelInfo, PromptFormat,
};

/// One scripted reply: text chunks streamed with a delay before each.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ScriptedTurn {
    pub chunks: Vec<String>,
    #[serde(default)]
    pub delay_ms: u64,
    /// How generation ends when not cancelled (default `stop`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<GenEnd>,
    /// After the chunks, the context ends the answer: [`LlmError::AnswerCut`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cut: bool,
}

impl ScriptedTurn {
    pub fn text(chunks: &[&str]) -> Self {
        Self {
            chunks: chunks.iter().map(|c| (*c).to_owned()).collect(),
            ..Self::default()
        }
    }

    /// `chunks`, then the end of the context.
    pub fn cut(chunks: &[&str]) -> Self {
        Self {
            cut: true,
            ..Self::text(chunks)
        }
    }

    pub fn slow(chunks: &[&str], delay_ms: u64) -> Self {
        Self {
            delay_ms,
            ..Self::text(chunks)
        }
    }
}

/// A reply chosen when some message of the request contains `contains`; with `seq2seq`,
/// when a `Seq2Seq` input (tag and text, e.g. `<2ru> 我在读书`) contains it instead. Chat
/// rules never match `Seq2Seq` inputs and the other way round.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScriptedRule {
    pub contains: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub seq2seq: bool,
    #[serde(flatten)]
    pub turn: ScriptedTurn,
}

/// Optional simulated model load: `steps` progress reports with `delay_ms` before each.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct ScriptedLoad {
    pub steps: u32,
    pub delay_ms: u64,
}

/// The whole script, loadable from JSON (`OFFLINEGLOSS_TEST_ENGINE`, research R13).
///
/// Each request takes the next queued `turns` entry; when they are used up, the first
/// matching `rules` entry; otherwise `fallback` (default: the single chunk "ok").
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Script {
    #[serde(default)]
    pub turns: Vec<ScriptedTurn>,
    #[serde(default)]
    pub rules: Vec<ScriptedRule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback: Option<ScriptedTurn>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub load: Option<ScriptedLoad>,
}

impl Script {
    pub fn turns(turns: Vec<ScriptedTurn>) -> Self {
        Self {
            turns,
            ..Self::default()
        }
    }
}

/// `LlmEngine` returning scripted replies; records every request for assertions.
pub struct ScriptedEngine {
    info: ModelInfo,
    queue: Mutex<VecDeque<ScriptedTurn>>,
    rules: Vec<ScriptedRule>,
    fallback: ScriptedTurn,
    requests: Mutex<Vec<GenRequest>>,
}

/// Sleeps `ms`, waking every 5 ms to check `cancel`; `false` if cancelled.
fn sleep_unless_cancelled(ms: u64, cancel: &CancelFlag) -> bool {
    let until = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < until {
        if cancel.is_cancelled() {
            return false;
        }
        std::thread::sleep(Duration::from_millis(5).min(until - Instant::now()));
    }
    !cancel.is_cancelled()
}

impl ScriptedEngine {
    pub fn new(script: Script) -> Self {
        Self::with_info(script, "scripted", 4096)
    }

    pub fn with_info(script: Script, model_id: &str, n_ctx: u32) -> Self {
        Self {
            info: ModelInfo {
                id: model_id.to_owned(),
                name: format!("Scripted ({model_id})"),
                n_ctx,
                threads: 1,
                prompt_format: PromptFormat::Chat,
            },
            queue: Mutex::new(script.turns.into()),
            rules: script.rules,
            fallback: script
                .fallback
                .unwrap_or_else(|| ScriptedTurn::text(&["ok"])),
            requests: Mutex::new(Vec::new()),
        }
    }

    /// Makes this a `lang_tag` (translation-only) or chat model.
    pub fn with_prompt_format(mut self, f: PromptFormat) -> Self {
        self.info.prompt_format = f;
        self
    }

    /// "Loads" the engine: runs the script's load phase, reporting progress in 0..=1;
    /// stops with [`LlmError::Cancelled`] when `cancel` is set (FR-009).
    pub fn load(
        script: Script,
        model_id: &str,
        n_ctx: u32,
        progress: &mut dyn FnMut(f32),
        cancel: &CancelFlag,
    ) -> Result<Self, LlmError> {
        if let Some(load) = script.load {
            for step in 1..=load.steps {
                if !sleep_unless_cancelled(load.delay_ms, cancel) {
                    return Err(LlmError::Cancelled);
                }
                progress(step as f32 / load.steps as f32);
            }
        }
        progress(1.0);
        Ok(Self::with_info(script, model_id, n_ctx))
    }

    /// Reads a [`Script`] from a JSON file.
    pub fn script_from_file(path: &Path) -> Result<Script, LlmError> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| LlmError::ModelLoad(format!("{}: {e}", path.display())))?;
        serde_json::from_str(&text)
            .map_err(|e| LlmError::ModelLoad(format!("{}: invalid script: {e}", path.display())))
    }

    /// Requests received so far.
    pub fn requests(&self) -> Vec<GenRequest> {
        self.requests.lock().unwrap().clone()
    }

    fn next_turn(&self, req: &GenRequest) -> ScriptedTurn {
        if let Some(t) = self.queue.lock().unwrap().pop_front() {
            return t;
        }
        self.rules
            .iter()
            .find(|r| match &req.input {
                GenInput::Chat(msgs) => {
                    !r.seq2seq && msgs.iter().any(|m| m.content.contains(&r.contains))
                }
                GenInput::Seq2Seq(text) => r.seq2seq && text.contains(&r.contains),
            })
            .map_or_else(|| self.fallback.clone(), |r| r.turn.clone())
    }
}

impl LlmEngine for ScriptedEngine {
    fn model_info(&self) -> &ModelInfo {
        &self.info
    }

    fn generate(
        &self,
        req: &GenRequest,
        cancel: &CancelFlag,
        on_text: &mut dyn FnMut(&str),
    ) -> Result<GenOutcome, LlmError> {
        self.requests.lock().unwrap().push(req.clone());
        let turn = self.next_turn(req);
        let start = Instant::now();
        let mut out = GenOutcome {
            text: String::new(),
            end: turn.end.unwrap_or(GenEnd::Stop),
            ttft_ms: 0,
            tokens: 0,
        };
        for chunk in &turn.chunks {
            if !sleep_unless_cancelled(turn.delay_ms, cancel) {
                out.end = GenEnd::Cancelled;
                return Ok(out);
            }
            if out.tokens == 0 {
                out.ttft_ms = start.elapsed().as_millis() as u64;
            }
            on_text(chunk);
            out.text.push_str(chunk);
            out.tokens += 1;
        }
        if cancel.is_cancelled() {
            out.end = GenEnd::Cancelled;
        } else if turn.cut {
            return Err(LlmError::AnswerCut);
        }
        Ok(out)
    }
}

/// [`EngineLoader`](crate::backend::EngineLoader) for the scripted engine
/// (specs/003-home-server T011): every load gets a fresh [`ScriptedEngine`] with the same
/// script and the spec's model id and prompt format; loads and engines are recorded.
#[derive(Clone, Default)]
pub struct ScriptedLoader {
    script: Script,
    loads: std::sync::Arc<Mutex<Vec<String>>>,
    engines: std::sync::Arc<Mutex<Vec<std::sync::Arc<ScriptedEngine>>>>,
}

impl ScriptedLoader {
    pub fn new(script: Script) -> Self {
        Self {
            script,
            ..Self::default()
        }
    }

    /// Model ids loaded so far, in order.
    pub fn loads(&self) -> Vec<String> {
        self.loads.lock().unwrap().clone()
    }

    /// Every request sent to any engine this loader made, in order.
    pub fn requests(&self) -> Vec<GenRequest> {
        self.engines
            .lock()
            .unwrap()
            .iter()
            .flat_map(|e| e.requests())
            .collect()
    }
}

/// A shared scripted engine, so the loader can still see its requests.
struct SharedEngine(std::sync::Arc<ScriptedEngine>);

impl LlmEngine for SharedEngine {
    fn model_info(&self) -> &ModelInfo {
        self.0.model_info()
    }

    fn generate(
        &self,
        req: &GenRequest,
        cancel: &CancelFlag,
        on_text: &mut dyn FnMut(&str),
    ) -> Result<GenOutcome, LlmError> {
        self.0.generate(req, cancel, on_text)
    }
}

impl crate::backend::EngineLoader for ScriptedLoader {
    fn load(
        &self,
        spec: &crate::backend::LoadSpec,
        progress: &mut dyn FnMut(f32),
        cancel: &CancelFlag,
    ) -> Result<Box<dyn LlmEngine>, LlmError> {
        let e = ScriptedEngine::load(
            self.script.clone(),
            &spec.model_id,
            spec.n_ctx,
            progress,
            cancel,
        )?
        .with_prompt_format(spec.prompt_format);
        let e = std::sync::Arc::new(e);
        self.loads.lock().unwrap().push(spec.model_id.clone());
        self.engines.lock().unwrap().push(e.clone());
        Ok(Box::new(SharedEngine(e)))
    }
}

// ------------------------------------------------------------------ catalog fixtures

use crate::lang::Lang;
use crate::llm::catalog::{CatalogModel, ModelCatalog};
use crate::sysmem::DeviceClass;

/// Writes a synthetic model `<dir>/<id>-<version>.gguf` and returns its catalog entry,
/// served from `<base_url>/<id>-<version>.gguf`.
pub fn publish_test_model(dir: &Path, base_url: &str, id: &str, version: &str) -> CatalogModel {
    let file = format!("{id}-{version}.gguf");
    let path = dir.join(&file);
    let size = TestGguf::qwen35(&format!("Test {id}")).write(&path);
    let sha256 = crate::dict::install::sha256_file(&path, &CancelFlag::new()).expect("sha256");
    CatalogModel {
        id: id.to_owned(),
        name: format!("Test model {id}"),
        family: "qwen35".into(),
        params_b: 0.1,
        version: version.to_owned(),
        file_size: size,
        sha256,
        url: format!("{base_url}/{file}"),
        mem_required: 200_000_000,
        recommended_for: vec![DeviceClass::Desktop, DeviceClass::Phone],
        langs: vec![Lang::Zh, Lang::En, Lang::Ru],
        license: "MIT".into(),
        attribution: "OfflineGloss tests".into(),
        source_url: "https://example.org/model".into(),
        description: None,
        default: false,
        kind: crate::llm::ModelKind::General,
        prompt_format: crate::llm::PromptFormat::Chat,
        speed: None,
        ttft_ms: None,
        note: None,
    }
}

/// Registers a synthetic catalog model `<data>/models/<id>.gguf` directly (no download)
/// and makes it active if no model is; returns the row.
pub fn install_test_model(
    paths: &crate::paths::Paths,
    config_file: &Path,
    id: &str,
) -> crate::llm::registry::InstalledModel {
    use crate::llm::registry;
    let db = crate::userdata::db::UserDb::open(&paths.user_db()).expect("open user.db");
    let file = paths.models_dir().join(format!("{id}.gguf"));
    std::fs::create_dir_all(paths.models_dir()).expect("models dir");
    let size = TestGguf::qwen35(&format!("Test {id}")).write(&file);
    let meta = crate::llm::gguf::read(&file).expect("valid test gguf").meta;
    // A private directory: tests run in parallel and use the same ids.
    let scratch = tempfile::tempdir().expect("temp dir");
    let mut item = publish_test_model(scratch.path(), "http://127.0.0.1:1", id, "1");
    item.file_size = size;
    let row = registry::catalog_row(&item, meta, size);
    registry::upsert(&db, &row).expect("insert model");
    registry::assign_first_role(&db, config_file, &row).expect("roles");
    row
}

/// Registers a synthetic translation-only catalog model (`lang_tag`, zh/en/ru) like
/// [`install_test_model`]; the first one becomes `translate.model`.
pub fn install_test_translation_model(
    paths: &crate::paths::Paths,
    config_file: &Path,
    id: &str,
) -> crate::llm::registry::InstalledModel {
    use crate::llm::registry;
    let db = crate::userdata::db::UserDb::open(&paths.user_db()).expect("open user.db");
    let file = paths.models_dir().join(format!("{id}.gguf"));
    std::fs::create_dir_all(paths.models_dir()).expect("models dir");
    let size = TestGguf::madlad(&format!("Test {id}")).write(&file);
    let meta = crate::llm::gguf::read(&file).expect("valid test gguf").meta;
    let scratch = tempfile::tempdir().expect("temp dir");
    let mut item = publish_test_model(scratch.path(), "http://127.0.0.1:1", id, "1");
    item.file_size = size;
    item.kind = crate::llm::ModelKind::Translation;
    item.prompt_format = PromptFormat::LangTag;
    let row = registry::catalog_row(&item, meta, size);
    registry::upsert(&db, &row).expect("insert model");
    registry::assign_first_role(&db, config_file, &row).expect("roles");
    row
}

/// A catalog document newer than the built-in one, so it is used once fetched.
pub fn model_catalog_json(models: &[CatalogModel]) -> String {
    serde_json::to_string_pretty(&ModelCatalog {
        format: 1,
        generated_at: "2099-01-01T00:00:00Z".into(),
        models: models.to_vec(),
    })
    .expect("serializable")
}

/// A format-2 catalog document (specs/007-model-choices `models-v2.json`), newer than the
/// built-in one.
pub fn model_catalog_v2_json(models: &[CatalogModel]) -> String {
    ModelCatalog {
        format: crate::llm::catalog::MODEL_CATALOG_FORMAT,
        generated_at: "2099-01-01T00:00:00Z".into(),
        models: models.to_vec(),
    }
    .to_pretty_json()
}

/// A script answering every eval item: explanations (a valid JSON with sense "book"),
/// and translations in the requested target language.
pub fn eval_script() -> Script {
    let answer = r#"{"lemma": "книга", "pos": "noun", "pronunciation": "", "meaning_in_context": "a book", "senses": ["book"], "examples": [], "notes": ""}"#;
    let rule = |contains: &str, text: &str| ScriptedRule {
        contains: contains.into(),
        seq2seq: false,
        turn: ScriptedTurn::text(&[text]),
    };
    Script {
        rules: vec![
            rule("Explanation language:", answer),
            rule("to Simplified Chinese.", "我在读书。"),
            rule("to English.", "I am reading."),
            rule("to Russian.", "Я читаю."),
        ],
        ..Script::default()
    }
}

/// An email for the writing check (008), and the model's answers to it: a phrase of each
/// request's system message, and the reply.
pub const WRITE_TEXT: &str = "Hi Anna,\n\nWe utilize the new contract. Could you please \
                              check it? She have waited for long.\n\nBest regards,\nTom";
pub const WRITE_ANSWERS: [(&str, &str); 6] = [
    ("What kind of text is this?", "request"),
    (
        "You check a text",
        r#"{"what":"Could you please check it?","who":"Anna","by_when":"","thanks":"","main_message":"Could you please check it?"}"#,
    ),
    (
        "You judge the tone",
        r#"{"words":"","tone":"fits","reason":"Polite and short."}"#,
    ),
    (
        "You check English grammar",
        r#"[{"n":3,"corrected":"She has waited for long."}]"#,
    ),
    (
        "You help a writer",
        r#"{"wordings":["We use the new contract."]}"#,
    ),
    // The tone of a part of a long text.
    (
        "You look for single sentences",
        r#"{"words":"","tone":"fits","reason":"Plain facts."}"#,
    ),
];

/// [`WRITE_ANSWERS`] as rules of a script.
pub fn write_rules() -> Vec<ScriptedRule> {
    WRITE_ANSWERS
        .iter()
        .map(|(contains, text)| ScriptedRule {
            contains: (*contains).into(),
            seq2seq: false,
            turn: ScriptedTurn::text(&[text]),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::ChatMessage;

    fn req(text: &str) -> GenRequest {
        GenRequest {
            input: GenInput::Chat(vec![ChatMessage::user(text)]),
            max_tokens: 10,
            temperature: 0.0,
            top_p: 1.0,
            grammar: None,
            json_schema: None,
        }
    }

    #[test]
    fn streams_chunks_in_order_and_records_requests() {
        let e = ScriptedEngine::new(Script::turns(vec![ScriptedTurn::text(&["Я ", "читаю"])]));
        let mut seen = Vec::new();
        let out = e
            .generate(&req("hi"), &CancelFlag::new(), &mut |t| {
                seen.push(t.to_owned())
            })
            .unwrap();
        assert_eq!(seen, ["Я ", "читаю"]);
        assert_eq!(
            (out.text.as_str(), out.end, out.tokens),
            ("Я читаю", GenEnd::Stop, 2)
        );
        assert_eq!(e.requests()[0].messages()[0].content, "hi");
    }

    #[test]
    fn rules_and_fallback_after_the_queue() {
        let script = Script {
            rules: vec![ScriptedRule {
                contains: "Chinese".into(),
                seq2seq: false,
                turn: ScriptedTurn::text(&["你好"]),
            }],
            ..Script::default()
        };
        let e = ScriptedEngine::new(script);
        let c = CancelFlag::new();
        assert_eq!(
            e.generate(&req("into Chinese"), &c, &mut |_| {})
                .unwrap()
                .text,
            "你好"
        );
        assert_eq!(
            e.generate(&req("other"), &c, &mut |_| {}).unwrap().text,
            "ok"
        );
    }

    fn seq2seq(text: &str) -> GenRequest {
        GenRequest {
            input: GenInput::Seq2Seq(text.to_owned()),
            ..req("")
        }
    }

    fn seq2seq_script() -> Script {
        Script {
            rules: vec![
                ScriptedRule {
                    contains: "<2ru> 我在读书".into(),
                    seq2seq: true,
                    turn: ScriptedTurn::slow(&["Я ", "читаю ", "книгу."], 20),
                },
                ScriptedRule {
                    contains: "Chinese".into(),
                    seq2seq: false,
                    turn: ScriptedTurn::text(&["你好"]),
                },
            ],
            ..Script::default()
        }
    }

    #[test]
    fn seq2seq_rules_match_tag_and_text_and_stream() {
        let e = ScriptedEngine::new(seq2seq_script());
        let mut seen = Vec::new();
        let out = e
            .generate(
                &seq2seq("<2ru> 我在读书。"),
                &CancelFlag::new(),
                &mut |t| seen.push(t.to_owned()),
            )
            .unwrap();
        assert_eq!(seen, ["Я ", "читаю ", "книгу."]);
        assert_eq!(
            (out.text.as_str(), out.end),
            ("Я читаю книгу.", GenEnd::Stop)
        );
        // Another target tag does not match.
        let c = CancelFlag::new();
        assert_eq!(
            e.generate(&seq2seq("<2en> 我在读书。"), &c, &mut |_| {})
                .unwrap()
                .text,
            "ok"
        );
        assert_eq!(
            e.requests()[0].input,
            GenInput::Seq2Seq("<2ru> 我在读书。".into())
        );
    }

    #[test]
    fn chat_and_seq2seq_rules_never_cross() {
        let e = ScriptedEngine::new(seq2seq_script());
        let c = CancelFlag::new();
        // A chat request containing the tag text does not use the Seq2Seq rule.
        assert_eq!(
            e.generate(&req("<2ru> 我在读书。"), &c, &mut |_| {})
                .unwrap()
                .text,
            "ok"
        );
        // A Seq2Seq input containing a chat rule's text does not use the chat rule.
        assert_eq!(
            e.generate(&seq2seq("<2zh> Chinese"), &c, &mut |_| {})
                .unwrap()
                .text,
            "ok"
        );
        assert_eq!(
            e.generate(&req("into Chinese"), &c, &mut |_| {})
                .unwrap()
                .text,
            "你好"
        );
    }

    #[test]
    fn seq2seq_honours_cancellation() {
        let e = ScriptedEngine::new(seq2seq_script());
        let cancel = CancelFlag::new();
        let c2 = cancel.clone();
        let out = e
            .generate(&seq2seq("<2ru> 我在读书。"), &cancel, &mut |_| {
                c2.cancel()
            })
            .unwrap();
        assert_eq!((out.text.as_str(), out.end), ("Я ", GenEnd::Cancelled));
    }

    #[test]
    fn honours_delay_and_stops_within_one_chunk_after_cancel() {
        let e = ScriptedEngine::new(Script::turns(vec![ScriptedTurn::slow(
            &["a", "b", "c", "d", "e"],
            40,
        )]));
        let cancel = CancelFlag::new();
        let c2 = cancel.clone();
        let t = Instant::now();
        let mut n = 0;
        let out = e
            .generate(&req("x"), &cancel, &mut |_| {
                n += 1;
                if n == 2 {
                    c2.cancel();
                }
            })
            .unwrap();
        assert_eq!(out.end, GenEnd::Cancelled);
        assert_eq!(out.text, "ab");
        assert!(out.ttft_ms >= 35, "first chunk waits for its delay");
        assert!(t.elapsed() < Duration::from_millis(150));
    }

    #[test]
    fn load_reports_progress_and_can_be_cancelled() {
        let script = Script {
            load: Some(ScriptedLoad {
                steps: 4,
                delay_ms: 10,
            }),
            ..Script::default()
        };
        let mut steps = Vec::new();
        ScriptedEngine::load(
            script.clone(),
            "m",
            4096,
            &mut |p| steps.push(p),
            &CancelFlag::new(),
        )
        .unwrap();
        assert_eq!(steps, [0.25, 0.5, 0.75, 1.0, 1.0]);

        let cancel = CancelFlag::new();
        let c2 = cancel.clone();
        let r = ScriptedEngine::load(
            script,
            "m",
            4096,
            &mut |p| {
                if p >= 0.5 {
                    c2.cancel()
                }
            },
            &cancel,
        );
        assert!(matches!(r, Err(LlmError::Cancelled)));
    }

    #[test]
    fn script_json_round_trip() {
        let json = r#"{"turns":[{"chunks":["a"],"delay_ms":5}],
                       "rules":[{"contains":"x","chunks":["y"]},
                                {"contains":"<2ru>","seq2seq":true,"chunks":["z"]}],
                       "load":{"steps":2,"delay_ms":1}}"#;
        let s: Script = serde_json::from_str(json).unwrap();
        assert_eq!(s.turns[0].delay_ms, 5);
        assert_eq!(s.rules[0].turn.chunks, ["y"]);
        assert!(!s.rules[0].seq2seq && s.rules[1].seq2seq);
        assert_eq!(s.load.unwrap().steps, 2);
    }
}
