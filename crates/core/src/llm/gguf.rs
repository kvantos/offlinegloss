//! Read-only GGUF header reader (specs/002-local-llm research R4, R10): the facts needed to
//! validate an imported model and to estimate its memory. Pure Rust, reads only the header
//! (metadata and tensor table), never the weights; no llama.cpp needed.

use std::fs::File;
use std::io::{BufReader, ErrorKind, Read, Seek};
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::{ModelKind, PromptFormat};
use crate::{CoreError, Result};

const MAGIC: &[u8; 4] = b"GGUF";
const DEFAULT_ALIGNMENT: u64 = 32;
/// Sanity limits so a corrupt header cannot make us allocate or loop forever.
const MAX_STRING: u64 = 64 << 20;
const MAX_ITEMS: u64 = 1 << 32;
const MAX_DIMS: u32 = 8;

/// Generative architectures known to the bundled llama.cpp (`llama-arch.cpp` of
/// llama-cpp-sys-2 0.1.161, without embedding-only, vision and audio models).
pub const SUPPORTED_ARCHS: &[&str] = &[
    "llama",
    "llama4",
    "deci",
    "falcon",
    "grok",
    "gpt2",
    "gptj",
    "gptneox",
    "mpt",
    "baichuan",
    "starcoder",
    "refact",
    "bloom",
    "stablelm",
    "qwen",
    "qwen2",
    "qwen2moe",
    "qwen2vl",
    "qwen3",
    "qwen3moe",
    "qwen3next",
    "qwen3vl",
    "qwen3vlmoe",
    "qwen35",
    "qwen35moe",
    "qwen4exp",
    "phi2",
    "phi3",
    "phimoe",
    "plamo",
    "plamo2",
    "plamo3",
    "codeshell",
    "orion",
    "internlm2",
    "minicpm",
    "minicpm3",
    "gemma",
    "gemma2",
    "gemma3",
    "gemma3n",
    "gemma4",
    "starcoder2",
    "mamba",
    "mamba2",
    "jamba",
    "falcon-h1",
    "xverse",
    "command-r",
    "cohere2",
    "cohere2moe",
    "dbrx",
    "olmo",
    "olmo2",
    "olmoe",
    "openelm",
    "arctic",
    "deepseek",
    "deepseek2",
    "deepseek32",
    "deepseek4",
    "chatglm",
    "glm4",
    "glm4moe",
    "bitnet",
    "t5",
    "jais",
    "jais2",
    "nemotron",
    "nemotron_h",
    "nemotron_h_moe",
    "exaone",
    "exaone4",
    "exaone-moe",
    "rwkv6",
    "rwkv6qwen2",
    "rwkv7",
    "arwkv7",
    "granite",
    "granitemoe",
    "granitehybrid",
    "granite_swa",
    "chameleon",
    "plm",
    "bailingmoe",
    "bailingmoe2",
    "bailingmoe3",
    "dots1",
    "arcee",
    "afmoe",
    "ernie4_5",
    "ernie4_5-moe",
    "hunyuan-moe",
    "hunyuan-dense",
    "smollm3",
    "gpt-oss",
    "lfm2",
    "lfm2moe",
    "smallthinker",
    "seed_oss",
    "grovemoe",
    "apertus",
    "minimax-m2",
    "minimax-m3",
    "mistral3",
    "mistral4",
    "mimo2",
    "step35",
    "kimi-linear",
    "kimi-k3",
    "nanbeige",
];

/// Model facts stored in `models.meta` (data-model.md §2 Models.meta) and used by the
/// memory estimate (§4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelMeta {
    pub arch: String,
    pub n_layer: u32,
    /// Layers that keep a full-length KV cache (research R4).
    pub n_layer_kv: u32,
    pub n_head_kv: u32,
    pub key_length: u32,
    pub value_length: u32,
    pub n_ctx_train: u32,
    pub has_chat_template: bool,
    /// What the model does (specs/007-model-choices data-model.md §4): from the catalog
    /// entry, or detected on import. Rows written by 002 have none: `general`.
    #[serde(default)]
    pub kind: ModelKind,
    /// How its input is built (§4); rows written by 002: `chat`.
    #[serde(default)]
    pub prompt_format: PromptFormat,
}

impl ModelMeta {
    /// f16 KV cache bytes at `n_ctx` tokens (data-model.md §4).
    pub fn kv_bytes(&self, n_ctx: u32) -> u64 {
        u64::from(self.n_layer_kv)
            * u64::from(n_ctx)
            * u64::from(self.n_head_kv)
            * (u64::from(self.key_length) + u64::from(self.value_length))
            * 2
    }
}

/// Everything read from a GGUF header.
#[derive(Debug, Clone, PartialEq)]
pub struct GgufInfo {
    pub version: u32,
    pub name: Option<String>,
    pub chat_template: Option<String>,
    pub meta: ModelMeta,
    pub file_size: u64,
    /// End offset of the tensor data the header describes, if every tensor type is known;
    /// otherwise the start of the last tensor.
    pub data_end: u64,
    pub tensor_count: u64,
}

impl GgufInfo {
    /// Checks an import candidate (FR-005, contracts/cli.md `model import`): supported
    /// architecture, a chat template (a translation-only model needs none), and tensor data that
    /// fits in the file.
    pub fn validate(&self, path: &Path) -> Result<()> {
        if !SUPPORTED_ARCHS.contains(&self.meta.arch.as_str()) {
            return Err(CoreError::invalid(
                path,
                format!("unsupported model architecture '{}'", self.meta.arch),
            ));
        }
        if self.chat_template.is_none() && self.meta.kind.is_general() {
            return Err(CoreError::invalid(
                path,
                "the model has no chat template (only chat/instruct models are supported)",
            ));
        }
        if self.tensor_count == 0 {
            return Err(CoreError::invalid(path, "the file contains no tensors"));
        }
        if self.data_end > self.file_size {
            return Err(CoreError::invalid(
                path,
                format!(
                    "truncated: the header describes {} bytes of data but the file has {}",
                    self.data_end, self.file_size
                ),
            ));
        }
        Ok(())
    }
}

/// Architectures with an encoder (llama.cpp runs them with `llama_encode`).
pub const ENCODER_DECODER_ARCHS: &[&str] = &["t5"];

/// `<2xx>` or `<2xx_Script>`: a MADLAD target-language token.
fn is_lang_tag(b: &[u8]) -> bool {
    b.starts_with(b"<2")
        && b.ends_with(b">")
        && b.len() >= 5
        && b[2..b.len() - 1]
            .iter()
            .all(|c| c.is_ascii_alphanumeric() || *c == b'_')
        && b[2].is_ascii_lowercase()
}

/// A metadata value; arrays keep only what the reader needs.
#[derive(Debug, Clone, PartialEq)]
enum Value {
    Int(i128),
    Float(f64),
    Bool(bool),
    Str(String),
    IntArray(Vec<i128>),
    BoolArray(Vec<bool>),
    /// Arrays of strings/floats/nested arrays: skipped, only the length is kept.
    OtherArray(u64),
}

impl Value {
    fn as_u32(&self) -> Option<u32> {
        match self {
            Value::Int(i) => u32::try_from(*i).ok(),
            // Per-layer arrays (e.g. head_count_kv): the largest value is conservative.
            Value::IntArray(v) => v.iter().max().and_then(|i| u32::try_from(*i).ok()),
            _ => None,
        }
    }
}

struct Reader<R> {
    r: R,
    path: std::path::PathBuf,
}

impl<R: Read + Seek> Reader<R> {
    fn err(&self, e: std::io::Error) -> CoreError {
        if e.kind() == ErrorKind::UnexpectedEof {
            CoreError::invalid(
                &self.path,
                "truncated: the file ends inside the GGUF header",
            )
        } else {
            CoreError::io(&self.path, e)
        }
    }

    fn bytes<const N: usize>(&mut self) -> Result<[u8; N]> {
        let mut b = [0u8; N];
        self.r.read_exact(&mut b).map_err(|e| self.err(e))?;
        Ok(b)
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.bytes()?))
    }
    fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(self.bytes()?))
    }
    fn skip(&mut self, n: u64) -> Result<()> {
        let n = i64::try_from(n).map_err(|_| CoreError::invalid(&self.path, "corrupt header"))?;
        self.r.seek_relative(n).map_err(|e| self.err(e))
    }
    fn len(&mut self, max: u64, what: &str) -> Result<u64> {
        let n = self.u64()?;
        if n > max {
            return Err(CoreError::invalid(
                &self.path,
                format!("corrupt header: {what} of {n}"),
            ));
        }
        Ok(n)
    }
    fn string(&mut self) -> Result<String> {
        let n = self.len(MAX_STRING, "string length")?;
        let mut buf = vec![0u8; n as usize];
        self.r.read_exact(&mut buf).map_err(|e| self.err(e))?;
        String::from_utf8(buf)
            .map_err(|_| CoreError::invalid(&self.path, "invalid UTF-8 in header"))
    }
    /// Reads the token list (an array), counting `<2xx>` language tags (007 research R1).
    fn count_lang_tags(&mut self) -> Result<usize> {
        let elem = self.u32()?;
        let n = self.len(MAX_ITEMS, "array length")?;
        if elem != 8 {
            return match elem {
                0 | 1 | 7 => self.skip(n),
                2 | 3 => self.skip(n * 2),
                4..=6 => self.skip(n * 4),
                10..=12 => self.skip(n * 8),
                _ => Err(CoreError::invalid(&self.path, "corrupt header: token list")),
            }
            .map(|()| 0);
        }
        let mut tags = 0;
        for _ in 0..n {
            let len = self.len(MAX_STRING, "string length")?;
            // Tags are short (`<2en>`, `<2zh_Latn>`); skip anything longer unread.
            if (5..=16).contains(&len) {
                let mut buf = vec![0u8; len as usize];
                self.r.read_exact(&mut buf).map_err(|e| self.err(e))?;
                if is_lang_tag(&buf) {
                    tags += 1;
                }
            } else {
                self.skip(len)?;
            }
        }
        Ok(tags)
    }

    fn skip_string(&mut self) -> Result<()> {
        let n = self.len(MAX_STRING, "string length")?;
        self.skip(n)
    }

    fn scalar(&mut self, ty: u32) -> Result<Value> {
        Ok(match ty {
            0 => Value::Int(i128::from(self.bytes::<1>()?[0])),
            1 => Value::Int(i128::from(i8::from_le_bytes(self.bytes()?))),
            2 => Value::Int(i128::from(u16::from_le_bytes(self.bytes()?))),
            3 => Value::Int(i128::from(i16::from_le_bytes(self.bytes()?))),
            4 => Value::Int(i128::from(self.u32()?)),
            5 => Value::Int(i128::from(i32::from_le_bytes(self.bytes()?))),
            6 => Value::Float(f64::from(f32::from_le_bytes(self.bytes()?))),
            7 => Value::Bool(self.bytes::<1>()?[0] != 0),
            8 => Value::Str(self.string()?),
            10 => Value::Int(i128::from(self.u64()?)),
            11 => Value::Int(i128::from(i64::from_le_bytes(self.bytes()?))),
            12 => Value::Float(f64::from_le_bytes(self.bytes()?)),
            _ => {
                return Err(CoreError::invalid(
                    &self.path,
                    format!("corrupt header: unknown value type {ty}"),
                ));
            }
        })
    }

    fn value(&mut self, ty: u32, keep_string: bool) -> Result<Value> {
        match ty {
            8 if !keep_string => {
                self.skip_string()?;
                Ok(Value::Str(String::new()))
            }
            9 => {
                let elem = self.u32()?;
                let n = self.len(MAX_ITEMS, "array length")?;
                match elem {
                    0..=5 | 10 | 11 => {
                        let mut v = Vec::with_capacity(n.min(4096) as usize);
                        for _ in 0..n {
                            if let Value::Int(i) = self.scalar(elem)? {
                                v.push(i);
                            }
                        }
                        Ok(Value::IntArray(v))
                    }
                    7 => {
                        let mut v = Vec::with_capacity(n.min(4096) as usize);
                        for _ in 0..n {
                            v.push(self.bytes::<1>()?[0] != 0);
                        }
                        Ok(Value::BoolArray(v))
                    }
                    6 => self.skip(n * 4).map(|()| Value::OtherArray(n)),
                    12 => self.skip(n * 8).map(|()| Value::OtherArray(n)),
                    8 => {
                        for _ in 0..n {
                            self.skip_string()?;
                        }
                        Ok(Value::OtherArray(n))
                    }
                    _ => Err(CoreError::invalid(
                        &self.path,
                        format!("corrupt header: unsupported array type {elem}"),
                    )),
                }
            }
            _ => self.scalar(ty),
        }
    }
}

/// (block size in elements, bytes per block) of a ggml tensor type.
fn type_size(ty: u32) -> Option<(u64, u64)> {
    Some(match ty {
        0 => (1, 4),
        1 | 30 => (1, 2),
        2 | 20 => (32, 18),
        3 => (32, 20),
        6 => (32, 22),
        7 => (32, 24),
        8 => (32, 34),
        9 => (32, 36),
        10 => (256, 84),
        11 | 21 => (256, 110),
        12 => (256, 144),
        13 => (256, 176),
        14 => (256, 210),
        15 => (256, 292),
        16 => (256, 66),
        17 => (256, 74),
        18 => (256, 98),
        19 => (256, 50),
        22 => (256, 82),
        23 => (256, 136),
        24 => (1, 1),
        25 => (1, 2),
        26 => (1, 4),
        27 | 28 => (1, 8),
        29 => (256, 56),
        34 => (256, 54),
        35 => (256, 66),
        39 => (32, 17),
        _ => return None,
    })
}

/// Reads the GGUF header of `path`.
pub fn read(path: &Path) -> Result<GgufInfo> {
    let file = File::open(path).map_err(|e| CoreError::io(path, e))?;
    let file_size = file.metadata().map_err(|e| CoreError::io(path, e))?.len();
    let mut r = Reader {
        r: BufReader::with_capacity(1 << 16, file),
        path: path.to_path_buf(),
    };
    let magic: [u8; 4] = r
        .bytes()
        .map_err(|_| CoreError::invalid(path, "not a GGUF file"))?;
    if &magic != MAGIC {
        return Err(CoreError::invalid(path, "not a GGUF model file"));
    }
    let version = r.u32()?;
    if !(2..=3).contains(&version) {
        return Err(CoreError::invalid(
            path,
            format!("unsupported GGUF version {version}"),
        ));
    }
    let tensor_count = r.len(MAX_ITEMS, "tensor count")?;
    let kv_count = r.len(MAX_ITEMS, "metadata count")?;

    let mut kv = std::collections::HashMap::new();
    let mut lang_tags = 0usize;
    for _ in 0..kv_count {
        let key = r.string()?;
        let ty = r.u32()?;
        if key == "tokenizer.ggml.tokens" && ty == 9 {
            lang_tags = r.count_lang_tags()?;
            continue;
        }
        let keep = key.starts_with("general.")
            || key == "tokenizer.chat_template"
            || !key.starts_with("tokenizer.");
        let v = r.value(ty, keep)?;
        if keep {
            kv.insert(key, v);
        }
    }

    let mut data_len = 0u64;
    for _ in 0..tensor_count {
        r.skip_string()?;
        let n_dims = r.u32()?;
        if n_dims > MAX_DIMS {
            return Err(CoreError::invalid(
                path,
                "corrupt header: tensor dimensions",
            ));
        }
        let mut elems: u64 = 1;
        for _ in 0..n_dims {
            elems = elems.saturating_mul(r.u64()?);
        }
        let ty = r.u32()?;
        let offset = r.u64()?;
        let end = match type_size(ty) {
            Some((block, bytes)) => {
                offset.saturating_add(elems.div_ceil(block).saturating_mul(bytes))
            }
            None => offset,
        };
        data_len = data_len.max(end);
    }
    let header_end = r.r.stream_position().map_err(|e| CoreError::io(path, e))?;

    let get = |k: &str| kv.get(k);
    let str_of = |k: &str| match get(k) {
        Some(Value::Str(s)) if !s.is_empty() => Some(s.clone()),
        _ => None,
    };
    let arch = str_of("general.architecture")
        .ok_or_else(|| CoreError::invalid(path, "missing general.architecture"))?;
    let u = |suffix: &str| get(&format!("{arch}.{suffix}")).and_then(Value::as_u32);

    let alignment = get("general.alignment")
        .and_then(Value::as_u32)
        .map_or(DEFAULT_ALIGNMENT, u64::from)
        .max(1);
    let data_start = header_end.div_ceil(alignment) * alignment;

    let n_layer = u("block_count").unwrap_or(0);
    let n_head = u("attention.head_count").unwrap_or(1).max(1);
    let n_head_kv = u("attention.head_count_kv").unwrap_or(n_head);
    let head_dim = u("embedding_length").map_or(0, |e| e / n_head);
    let meta = ModelMeta {
        n_layer,
        n_layer_kv: full_kv_layers(&kv, &arch, n_layer),
        n_head_kv,
        key_length: u("attention.key_length").unwrap_or(head_dim),
        value_length: u("attention.value_length").unwrap_or(head_dim),
        n_ctx_train: u("context_length").unwrap_or(0),
        has_chat_template: str_of("tokenizer.chat_template").is_some(),
        arch: arch.clone(),
        kind: ModelKind::General,
        prompt_format: PromptFormat::Chat,
    };
    // data-model.md §4: an encoder-decoder with `<2xx>` target-language tokens (MADLAD).
    let meta = if ENCODER_DECODER_ARCHS.contains(&arch.as_str()) && lang_tags > 0 {
        ModelMeta {
            kind: ModelKind::Translation,
            prompt_format: PromptFormat::LangTag,
            ..meta
        }
    } else {
        meta
    };
    Ok(GgufInfo {
        version,
        name: str_of("general.name"),
        chat_template: str_of("tokenizer.chat_template"),
        meta,
        file_size,
        data_end: data_start.saturating_add(data_len),
        tensor_count,
    })
}

/// Layers with a full-length KV cache (research R4): hybrid models with
/// `full_attention_interval` (Qwen3.5) keep one per interval; sliding-window patterns
/// (Gemma) count only full-attention layers, minus layers sharing another layer's cache.
/// Unknown layouts count every layer (over-estimate).
fn full_kv_layers(kv: &std::collections::HashMap<String, Value>, arch: &str, n_layer: u32) -> u32 {
    let get = |k: &str| kv.get(&format!("{arch}.{k}"));
    if let Some(i) = get("full_attention_interval")
        .and_then(Value::as_u32)
        .filter(|i| *i > 0)
    {
        return n_layer / i;
    }
    let shared = get("attention.shared_kv_layers")
        .and_then(Value::as_u32)
        .unwrap_or(0);
    let own = n_layer.saturating_sub(shared) as usize;
    if let Some(Value::BoolArray(swa)) = get("attention.sliding_window_pattern") {
        return swa.iter().take(own).filter(|s| !**s).count() as u32;
    }
    own as u32
}
