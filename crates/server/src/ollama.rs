//! Ollama as the server's engine (specs/003-home-server research R9, FR-008).
//!
//! [`OllamaBackend`] implements [`Backend`] like `LocalBackend`, but the models are the ones
//! named in `server.ollama_model` / `server.ollama_translate_model`; prompts, dictionaries
//! and output checks stay in core ([`service`]). [`OllamaEngine`] implements [`LlmEngine`]
//! over `POST /api/chat`. No memory check and no idle unload here: Ollama manages its
//! memory, `keep_alive` comes from `model.idle_unload_secs`.

use std::future::Future;
use std::sync::Arc;
use std::time::{Duration, Instant};

use offlinegloss_core::CoreError;
use offlinegloss_core::api::{
    BackendInfo, DeltaEvent, DictionaryEvent, EngineInfo, ExplainApiRequest, ExplainResult,
    MetaEvent, ModelRole, Operation, StreamEvent, TranslateApiRequest, TranslateResult,
    WordingsRequest, WordingsResult,
};
use offlinegloss_core::backend::{self, Backend};
use offlinegloss_core::cancel::CancelFlag;
use offlinegloss_core::lang::Lang;
use offlinegloss_core::llm::explain::{self, ExplainRequest};
use offlinegloss_core::llm::translate::{self, TranslateRequest};
use offlinegloss_core::llm::{
    GenEnd, GenInput, GenOutcome, GenRequest, LlmEngine, LlmError, ModelInfo, PromptFormat, service,
};
use offlinegloss_core::paths::Paths;
use offlinegloss_core::phrase::{self, PhraseModelResult, PhraseQuery};
use offlinegloss_core::settings::Settings;
use offlinegloss_core::sysmem::DeviceClass;
use offlinegloss_core::userdata::db::UserDb;
use offlinegloss_core::write::{self, Analysis, CheckRequest, ModelRun, analyze, wording};
use serde::ser::{Serialize, SerializeMap, Serializer};
use serde_json::{Map, Value, json};

/// `model_reason` of a request that did not name a model.
pub const REASON: &str = "ollama";
/// How long connecting to Ollama may take before it counts as not running.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
/// How often a waiting request looks at its cancel flag.
const CANCEL_POLL: Duration = Duration::from_millis(25);

/// JSON with the `properties` of a schema in the order of its `required` list. Ollama makes
/// the model fill the fields in the order they are sent, and [`Value`] sorts them by name:
/// the model would then judge before it has copied the words it judges.
struct InOrder<'a>(&'a Value);

/// The fields of an object, `first` before the others.
struct Fields<'a> {
    map: &'a Map<String, Value>,
    first: Vec<&'a str>,
}

impl std::fmt::Display for InOrder<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&serde_json::to_string(self).map_err(|_| std::fmt::Error)?)
    }
}

impl Serialize for InOrder<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self.0 {
            Value::Object(map) => {
                let mut out = s.serialize_map(Some(map.len()))?;
                for (k, v) in map {
                    match (k.as_str(), v, map.get("required")) {
                        ("properties", Value::Object(fields), Some(Value::Array(names))) => {
                            let first = names.iter().filter_map(Value::as_str).collect();
                            out.serialize_entry(k, &Fields { map: fields, first })?;
                        }
                        _ => out.serialize_entry(k, &InOrder(v))?,
                    }
                }
                out.end()
            }
            Value::Array(items) => s.collect_seq(items.iter().map(InOrder)),
            v => v.serialize(s),
        }
    }
}

impl Serialize for Fields<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let first = self.first.iter().filter_map(|k| self.map.get_key_value(*k));
        let others = self
            .map
            .iter()
            .filter(|(k, _)| !self.first.contains(&k.as_str()));
        s.collect_map(first.chain(others).map(|(k, v)| (k, InOrder(v))))
    }
}

/// The HTTP side shared by the engines of one backend: Ollama's URL, a client and the
/// runtime it runs on (the generation thread blocks on it).
struct Client {
    url: String,
    http: reqwest::Client,
    rt: Option<tokio::runtime::Runtime>,
    keep_alive: i64,
}

impl Client {
    fn new(url: &str, idle_unload_secs: u64) -> Result<Self, String> {
        // One worker of its own: hyper's connection tasks must keep running between
        // requests, so that a cancelled request's connection really closes.
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("ollama-client")
            .enable_all()
            .build()
            .map_err(|e| format!("cannot start the Ollama client: {e}"))?;
        let http = reqwest::Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .build()
            .map_err(|e| format!("cannot start the Ollama client: {e}"))?;
        Ok(Self {
            url: url.trim_end_matches('/').to_owned(),
            http,
            rt: Some(rt),
            // Ollama: a negative keep_alive keeps the model loaded; ours is 0 for "never".
            keep_alive: match idle_unload_secs {
                0 => -1,
                n => n.min(i64::MAX as u64) as i64,
            },
        })
    }

    fn block_on<F: Future>(&self, f: F) -> F::Output {
        self.rt.as_ref().expect("runtime until drop").block_on(f)
    }

    fn unreachable(&self) -> LlmError {
        LlmError::EngineUnavailable(format!(
            "Ollama at {} is not reachable; start it (`ollama serve`) or check \
             server.ollama_url",
            self.url
        ))
    }

    /// The names of the models Ollama has (`GET /api/tags`).
    fn models(&self) -> Result<Vec<String>, LlmError> {
        self.block_on(async {
            let res = self
                .http
                .get(format!("{}/api/tags", self.url))
                .timeout(CONNECT_TIMEOUT * 2)
                .send()
                .await
                .map_err(|e| self.failed(&e))?;
            let body: Value =
                serde_json::from_slice(&res.bytes().await.map_err(|e| self.failed(&e))?)
                    .map_err(|_| self.broke_off())?;
            Ok(body["models"]
                .as_array()
                .map(|m| {
                    m.iter()
                        .filter_map(|m| m["name"].as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default())
        })
    }

    /// Ollama took the connection but closed it without a (whole) answer: killed for
    /// lack of memory while loading a model, or stopped.
    fn broke_off(&self) -> LlmError {
        LlmError::EngineUnavailable(format!(
            "the connection to Ollama at {} broke off; Ollama may have run out of memory or \
             stopped (see its log)",
            self.url
        ))
    }

    /// A request that got no answer: [`Client::unreachable`] when no connection was made.
    fn failed(&self, e: &reqwest::Error) -> LlmError {
        if e.is_connect() {
            self.unreachable()
        } else {
            self.broke_off()
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        // The last owner may be dropped inside an async task (server shutdown), where
        // dropping a runtime would panic.
        if let Some(rt) = self.rt.take() {
            rt.shutdown_background();
        }
    }
}

/// Ollama's error for `model`, as ours (research R5): a missing model and other failures
/// are `engine_unavailable`, a model too big for the memory is `memory`.
fn ollama_error(status: Option<u16>, message: &str, model: &str) -> LlmError {
    let lower = message.to_lowercase();
    if lower.contains("memory") {
        LlmError::EngineMemory(format!(
            "not enough memory for '{model}' in Ollama: {message}"
        ))
    } else if status == Some(404) || lower.contains("not found") {
        LlmError::EngineUnavailable(format!(
            "Ollama has no model '{model}'; run `ollama pull {model}` on the server"
        ))
    } else {
        LlmError::EngineUnavailable(format!("Ollama failed with '{model}': {message}"))
    }
}

/// The token count in Ollama's context error ("request (6120 tokens) exceeds…"); 0 when it
/// gives none.
fn tokens_in(message: &str) -> usize {
    message
        .split_once(" tokens")
        .and_then(|(before, _)| before.rsplit(['(', ' ']).next())
        .and_then(|n| n.parse().ok())
        .unwrap_or(0)
}

/// Older versions of Ollama cut a prompt that is too long from its start without an error;
/// then far fewer tokens were read than were sent (010 research R7.5).
fn check_prompt_read(read: u64, body: &Value) -> Result<(), LlmError> {
    let sent: usize = body["messages"]
        .as_array()
        .map(|m| {
            m.iter()
                .filter_map(|m| m["content"].as_str())
                .map(offlinegloss_core::llm::estimate_tokens)
                .sum()
        })
        .unwrap_or(0);
    if read > 0 && (read as usize) * 2 < sent {
        return Err(LlmError::EngineUnavailable(format!(
            "Ollama on the server read only {read} of about {sent} tokens of the request; it is \
             too old for long texts, update it"
        )));
    }
    Ok(())
}

/// Runs `f` until it completes or `cancel` is set (`None`); dropping `f` closes its
/// connection, which makes Ollama stop generating.
async fn or_cancel<F: Future>(f: F, cancel: &CancelFlag) -> Option<F::Output> {
    let watch = async {
        while !cancel.is_cancelled() {
            tokio::time::sleep(CANCEL_POLL).await;
        }
    };
    tokio::select! {
        out = f => Some(out),
        () = watch => None,
    }
}

/// One Ollama model as an [`LlmEngine`] (`POST /api/chat`, streamed).
pub struct OllamaEngine {
    client: Arc<Client>,
    info: ModelInfo,
}

impl OllamaEngine {
    fn new(client: Arc<Client>, model: &str, n_ctx: u32) -> Self {
        Self {
            client,
            info: ModelInfo {
                id: model.to_owned(),
                name: model.to_owned(),
                // Sent as `num_ctx`, so requests are sized as for the own engine
                // (specs/010-long-texts research R7).
                n_ctx,
                threads: 0,
                prompt_format: PromptFormat::Chat,
            },
        }
    }

    /// The `/api/chat` body for `req` (research R9).
    fn body(&self, req: &GenRequest) -> Result<Value, LlmError> {
        let GenInput::Chat(messages) = &req.input else {
            return Err(LlmError::Engine(
                "Ollama models take chat requests only".into(),
            ));
        };
        let mut body = json!({
            "model": self.info.id,
            "messages": messages,
            "stream": true,
            "think": false,
            "options": {
                "temperature": req.temperature,
                "top_p": req.top_p,
                "num_predict": req.max_tokens,
                "num_ctx": self.info.n_ctx,
            },
            // Refuse instead of cutting the prompt (010 R7); older versions ignore it.
            "truncate": false,
            "keep_alive": self.client.keep_alive,
        });
        if let Some(schema) = &req.json_schema {
            body["format"] = schema.clone();
        }
        Ok(body)
    }

    async fn stream(
        &self,
        body: Value,
        cancel: &CancelFlag,
        on_text: &mut dyn FnMut(&str),
    ) -> Result<GenOutcome, LlmError> {
        let c = &self.client;
        let model = self.info.id.as_str();
        let started = Instant::now();
        let mut out = GenOutcome {
            text: String::new(),
            end: GenEnd::Cancelled,
            ttft_ms: 0,
            tokens: 0,
        };
        let send = c
            .http
            .post(format!("{}/api/chat", c.url))
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(InOrder(&body).to_string())
            .send();
        let Some(res) = or_cancel(send, cancel).await else {
            return Ok(out);
        };
        let mut res = res.map_err(|e| c.failed(&e))?;
        let status = res.status();
        if !status.is_success() {
            let text = or_cancel(res.text(), cancel)
                .await
                .and_then(Result::ok)
                .unwrap_or_default();
            let message = serde_json::from_str::<Value>(&text)
                .ok()
                .and_then(|v| v["error"].as_str().map(str::to_owned))
                .unwrap_or_else(|| status.to_string());
            if status.as_u16() == 400 && message.to_lowercase().contains("context") {
                return Err(LlmError::ContextFull {
                    tokens: tokens_in(&message),
                    n_ctx: self.info.n_ctx,
                });
            }
            return Err(ollama_error(Some(status.as_u16()), &message, model));
        }
        let mut buf: Vec<u8> = Vec::new();
        loop {
            let Some(chunk) = or_cancel(res.chunk(), cancel).await else {
                return Ok(out);
            };
            let Some(bytes) = chunk.map_err(|_| c.broke_off())? else {
                return Err(c.broke_off());
            };
            buf.extend_from_slice(&bytes);
            while let Some(i) = buf.iter().position(|&b| b == b'\n') {
                let line: Vec<u8> = buf.drain(..=i).collect();
                if line.iter().all(u8::is_ascii_whitespace) {
                    continue;
                }
                let v: Value = serde_json::from_slice(&line).map_err(|_| c.broke_off())?;
                if let Some(e) = v["error"].as_str() {
                    return Err(ollama_error(None, e, model));
                }
                if let Some(t) = v["message"]["content"].as_str()
                    && !t.is_empty()
                {
                    if out.text.is_empty() {
                        out.ttft_ms = started.elapsed().as_millis() as u64;
                    }
                    out.text.push_str(t);
                    on_text(t);
                }
                if v["done"].as_bool() == Some(true) {
                    out.tokens = v["eval_count"].as_u64().unwrap_or(0) as u32;
                    let wanted = body["options"]["num_predict"].as_u64().unwrap_or(0);
                    out.end = match v["done_reason"].as_str() {
                        // Stopped by the end of the context before `num_predict` (010 R7).
                        Some("length") if u64::from(out.tokens) < wanted => {
                            return Err(LlmError::AnswerCut);
                        }
                        Some("length") => GenEnd::MaxTokens,
                        _ => GenEnd::Stop,
                    };
                    if let Some(read) = v["prompt_eval_count"].as_u64() {
                        check_prompt_read(read, &body)?;
                    }
                    return Ok(out);
                }
            }
        }
    }
}

impl LlmEngine for OllamaEngine {
    fn model_info(&self) -> &ModelInfo {
        &self.info
    }

    fn generate(
        &self,
        req: &GenRequest,
        cancel: &CancelFlag,
        on_text: &mut dyn FnMut(&str),
    ) -> Result<GenOutcome, LlmError> {
        let body = self.body(req)?;
        self.client.block_on(self.stream(body, cancel, on_text))
    }
}

/// See the module documentation.
pub struct OllamaBackend {
    paths: Paths,
    settings: Settings,
    client: Arc<Client>,
    /// `server.ollama_model`: explanations, and translations unless `translate_model`.
    model: String,
    translate_model: Option<String>,
}

impl OllamaBackend {
    /// The context sent as `num_ctx`: `model.context`, else the device class default.
    fn context(&self) -> u32 {
        match self.settings.model.context {
            0 => DeviceClass::current().default_context(),
            n => n,
        }
    }

    /// From the `[server]` settings; an error (for a usage error) when no model is set.
    pub fn new(paths: Paths, settings: Settings) -> Result<Self, String> {
        let s = &settings.server;
        let model = s
            .ollama_model
            .clone()
            .filter(|m| !m.trim().is_empty())
            .ok_or(
                "Ollama as the engine needs a model: --ollama-model <NAME> or \
                 `offlinegloss config set server.ollama_model <NAME>`",
            )?;
        let translate_model = s
            .ollama_translate_model
            .clone()
            .filter(|m| !m.trim().is_empty() && *m != model);
        let client = Client::new(&s.ollama_url, settings.model.idle_unload_secs)?;
        Ok(Self {
            paths,
            client: Arc::new(client),
            model,
            translate_model,
            settings,
        })
    }

    pub fn url(&self) -> &str {
        &self.client.url
    }

    fn translate_model(&self) -> &str {
        self.translate_model.as_deref().unwrap_or(&self.model)
    }

    /// Startup check: one warning each when Ollama is not running or lacks a model.
    /// Never fatal: dictionaries work without Ollama (spec US4 scenario 2).
    pub fn check(&self) -> Vec<String> {
        let have = match self.client.models() {
            Ok(m) => m,
            Err(e) => {
                return vec![format!(
                    "{e}; translate and explain answer \"engine_unavailable\" until it runs"
                )];
            }
        };
        let mut wanted = vec![self.model.as_str()];
        wanted.extend(self.translate_model.as_deref());
        wanted
            .into_iter()
            .filter(|m| !have.iter().any(|h| h == m || *h == format!("{m}:latest")))
            .map(|m| format!("Ollama has no model '{m}'; run `ollama pull {m}` on the server"))
            .collect()
    }

    /// The model for a request: the one it names, if this server offers it, else
    /// `default`; with the reason.
    fn choose<'a>(
        &'a self,
        explicit: Option<&'a str>,
        default: &'a str,
    ) -> Result<(&'a str, &'static str), LlmError> {
        match explicit {
            None => Ok((default, REASON)),
            Some(m) if m == self.model || Some(m) == self.translate_model.as_deref() => {
                Ok((m, "explicit"))
            }
            Some(m) => {
                let mut offered = vec![self.model.as_str()];
                offered.extend(self.translate_model.as_deref());
                Err(CoreError::NotFound(format!(
                    "model '{m}' is not offered by this server (Ollama models: {})",
                    offered.join(", ")
                ))
                .into())
            }
        }
    }

    fn meta(model: &str, reason: &str, detected_from: Option<Lang>) -> StreamEvent {
        StreamEvent::Meta(MetaEvent {
            model: model.to_owned(),
            model_reason: reason.to_owned(),
            notes: Vec::new(),
            detected_from,
        })
    }
}

impl Backend for OllamaBackend {
    fn info(&self) -> Result<BackendInfo, LlmError> {
        let role = |id: &str, roles: &[&str]| ModelRole {
            id: id.to_owned(),
            name: id.to_owned(),
            kind: "general".into(),
            roles: roles.iter().map(|r| (*r).to_owned()).collect(),
        };
        let models = match &self.translate_model {
            None => vec![role(&self.model, &["explain", "translate"])],
            Some(t) => vec![role(&self.model, &["explain"]), role(t, &["translate"])],
        };
        Ok(BackendInfo {
            engine: EngineInfo {
                kind: "ollama".into(),
                url: Some(self.client.url.clone()),
            },
            models,
            languages: Lang::ALL.to_vec(),
            dictionaries: backend::dictionary_infos(&self.paths)?,
            operations: Operation::ALL.to_vec(),
            features: offlinegloss_core::api::FEATURES.map(str::to_owned).to_vec(),
        })
    }

    fn translate(
        &self,
        req: &TranslateApiRequest,
        cancel: &CancelFlag,
        on_event: &mut dyn FnMut(StreamEvent),
    ) -> Result<TranslateResult, LlmError> {
        translate::validate_text(&req.text)?;
        let (source, detected) = translate::source_lang(&req.text, req.from)?;
        let to = translate::target_lang(req.to, source, self.settings.translate.target)?;
        let (model, reason) = self.choose(req.model.as_deref(), self.translate_model())?;
        on_event(Self::meta(model, reason, detected.then_some(source)));
        let engine = OllamaEngine::new(self.client.clone(), model, self.context());
        let started = Instant::now();
        let t = service::translate(
            &engine,
            &TranslateRequest {
                text: req.text.clone(),
                from: req.from,
                to,
            },
            DeviceClass::current().max_part_tokens(),
            cancel,
            &mut |c| on_event(StreamEvent::Delta(DeltaEvent { text: c.to_owned() })),
        )?;
        if t.cancelled {
            return Err(LlmError::Cancelled);
        }
        Ok(TranslateResult {
            text: t.text,
            from: t.from,
            to: t.to,
            detected: t.detected,
            model: t.model_id,
            model_reason: reason.to_owned(),
            notes: Vec::new(),
            parts: t.parts,
            ms: started.elapsed().as_millis() as u64,
        })
    }

    fn explain(
        &self,
        req: &ExplainApiRequest,
        cancel: &CancelFlag,
        on_event: &mut dyn FnMut(StreamEvent),
    ) -> Result<ExplainResult, LlmError> {
        let (word, context) = explain::validate(&req.word, req.context.as_deref())?;
        let hits = backend::explain_dictionary(&self.paths, &word, req.from)?;
        on_event(StreamEvent::Dictionary(DictionaryEvent {
            entries: hits.clone(),
        }));
        let word_lang = explain::word_lang(&word, req.from, &hits)?;
        let (model, reason) = self.choose(req.model.as_deref(), &self.model)?;
        on_event(Self::meta(
            model,
            reason,
            req.from.is_none().then_some(word_lang),
        ));
        let engine = OllamaEngine::new(self.client.clone(), model, self.context());
        let explanation = service::explain(
            &engine,
            &ExplainRequest {
                word,
                context,
                lang: req.lang.unwrap_or(self.settings.explain.lang),
                from: req.from,
            },
            &hits,
            cancel,
        )?;
        Ok(ExplainResult {
            explanation,
            model_reason: reason.to_owned(),
            notes: Vec::new(),
        })
    }

    /// Uses the model for explanations, like the local engine.
    fn write_analyze(
        &self,
        req: &CheckRequest,
        cancel: &CancelFlag,
        on_event: &mut dyn FnMut(StreamEvent),
    ) -> Result<(Analysis, ModelRun), LlmError> {
        write::validate_text(&req.text)?;
        analyze::validate_request(req)?;
        let (model, reason) = self.choose(req.model.as_deref(), &self.model)?;
        on_event(Self::meta(model, reason, None));
        let engine = OllamaEngine::new(self.client.clone(), model, self.context());
        let started = Instant::now();
        let analysis = analyze::analyze(&engine, req, &self.settings.write, cancel, &mut |step| {
            on_event(backend::findings_event(step))
        })?;
        let run = ModelRun {
            id: model.to_owned(),
            reason: reason.to_owned(),
            notes: Vec::new(),
            ms: started.elapsed().as_millis() as u64,
            error: None,
        };
        Ok((analysis, run))
    }

    fn checks_in_steps(&self) -> bool {
        true
    }

    fn write_model(
        &self,
        model: Option<&str>,
        _cancel: &CancelFlag,
        on_event: &mut dyn FnMut(StreamEvent),
    ) -> Result<(ModelInfo, ModelRun), LlmError> {
        let (model, reason) = self.choose(model, &self.model)?;
        on_event(Self::meta(model, reason, None));
        let engine = OllamaEngine::new(self.client.clone(), model, self.context());
        let run = ModelRun {
            id: model.to_owned(),
            reason: reason.to_owned(),
            notes: Vec::new(),
            ms: 0,
            error: None,
        };
        Ok((engine.info, run))
    }

    fn write_generate(
        &self,
        model_id: &str,
        req: &GenRequest,
        cancel: &CancelFlag,
        on_text: &mut dyn FnMut(&str),
    ) -> Result<GenOutcome, LlmError> {
        OllamaEngine::new(self.client.clone(), model_id, self.context())
            .generate(req, cancel, on_text)
    }

    fn write_wordings(
        &self,
        req: &WordingsRequest,
        cancel: &CancelFlag,
        on_event: &mut dyn FnMut(StreamEvent),
    ) -> Result<WordingsResult, LlmError> {
        let place = wording::place_in(
            &req.text,
            req.format.unwrap_or_default(),
            req.start,
            req.end,
        )?;
        if let Some(p) = &req.problem {
            wording::validate_problem(p)?;
        }
        let (model, reason) = self.choose(req.model.as_deref(), &self.model)?;
        on_event(Self::meta(model, reason, None));
        let engine = OllamaEngine::new(self.client.clone(), model, self.context());
        let started = Instant::now();
        let found = wording::wordings(
            &engine,
            &req.text,
            &place,
            req.problem.as_deref(),
            req.needs_fact,
            req.audience.unwrap_or(self.settings.write.audience),
            cancel,
        )?;
        Ok(WordingsResult {
            place,
            suggestions: found.suggestions,
            model: model.to_owned(),
            model_reason: reason.to_owned(),
            notes: Vec::new(),
            ms: started.elapsed().as_millis() as u64,
        })
    }

    /// Uses the model for explanations, like the local engine; the answer is checked against
    /// the server's English dictionaries (specs/009-phrase-finder R5).
    fn phrase_model(
        &self,
        req: &PhraseQuery,
        cancel: &CancelFlag,
        on_event: &mut dyn FnMut(StreamEvent),
    ) -> Result<PhraseModelResult, LlmError> {
        phrase::validate_model_query(req)?;
        let dicts = phrase::checks::english_dictionaries(
            &UserDb::open(&self.paths.user_db())?,
            &self.paths,
        )?;
        let (model, reason) = self.choose(req.model.as_deref(), &self.model)?;
        on_event(Self::meta(model, reason, None));
        let engine = OllamaEngine::new(self.client.clone(), model, self.context());
        let started = Instant::now();
        let part = phrase::ask_model(&engine, req, &dicts, cancel)?;
        Ok(PhraseModelResult {
            groups: part.groups,
            skipped: part.skipped,
            model: ModelRun {
                id: model.to_owned(),
                reason: reason.to_owned(),
                notes: Vec::new(),
                ms: started.elapsed().as_millis() as u64,
                error: None,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_fields_keep_the_order_of_the_prompt() {
        let body = json!({"format": {
            "required": ["words", "tone"],
            "properties": {
                "extra": {"type": "string"},
                "tone": {"enum": ["b", "a"]},
                "words": {"items": {
                    "required": ["n", "corrected"],
                    "properties": {"corrected": {}, "n": {}},
                }},
            },
        }});
        let sent = InOrder(&body).to_string();
        let at = |name: &str| sent.find(&format!("\"{name}\":")).unwrap();
        assert!(
            at("words") < at("tone") && at("tone") < at("extra"),
            "{sent}"
        );
        assert!(at("n") < at("corrected"), "{sent}");
        assert_eq!(serde_json::from_str::<Value>(&sent).unwrap(), body);
    }

    #[test]
    fn errors_are_sorted_by_what_the_user_can_do() {
        let e = ollama_error(
            Some(404),
            "model \"x\" not found, try pulling it first",
            "x",
        );
        assert_eq!(e.code(), "engine_unavailable");
        assert!(e.to_string().contains("ollama pull x"));
        let e = ollama_error(Some(500), "model requires more system memory (5 GiB)", "x");
        assert_eq!(e.code(), "memory");
        let e = ollama_error(None, "CUDA error: out of memory", "x");
        assert_eq!(e.code(), "memory");
        let e = ollama_error(Some(500), "llama runner process has terminated", "x");
        assert_eq!(e.code(), "engine_unavailable");
        assert!(e.to_string().contains("llama runner"));
    }
}
