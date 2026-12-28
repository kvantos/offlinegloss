//! The MCP tools (specs/003-home-server contracts/mcp-tools.md, research R8): `lookup`,
//! `suggest`, `translate`, `explain`, `check_text`, `suggest_wordings` (specs/008-writing-assistant
//! contracts/mcp-tools.md), `find_phrases` (specs/009-phrase-finder) and `info`, served over stdio by `offlinegloss mcp` and
//! over streamable HTTP at `/mcp` by `offlinegloss serve`.
//!
//! Every tool answers with `structuredContent` = the HTTP API response for the same request
//! and one short `text` rendering. Errors are tool results with `isError: true` and
//! `structuredContent: {"error": {code, message}}` (FR-023). Generations go through the
//! [`Worker`], so they run one at a time like on the HTTP API (research R3); dictionary
//! queries never wait for it.

use std::future::Future;
use std::time::{Duration, Instant};

use offlinegloss_core::api::{
    ApiError, BreaksRequest, BreaksResult, ErrorBody, ErrorCode, ExplainApiRequest, ExplainResult,
    LoadState, LookupParams, RepairRequest, ServerInfo, StreamEvent, StructureResult,
    SuggestResult, TextRequest, TranslateApiRequest, TranslateResult, WordingsRequest,
    WordingsResult,
};
use offlinegloss_core::dict::render::entry_to_text;
use offlinegloss_core::dict::{EntryHit, LookupResult, MatchKind};
use offlinegloss_core::lang::Lang;
use offlinegloss_core::llm::explain::{self, ExplanationBody};
use offlinegloss_core::llm::translate;
use offlinegloss_core::paths::Paths;
use offlinegloss_core::phrase::{self, PhraseQuery, PhraseResult};
use offlinegloss_core::structure::repair::RepairResult;
use offlinegloss_core::structure::{Format, ParagraphChoice, ParagraphKind};
use offlinegloss_core::write::{
    Category, CheckRequest, CheckResult, PARAGRAPHS_ONLY, Part, WriteSettings, language_of,
    parts::SectionRef, validate_text, wording,
};
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{
    CallToolResult, ContentBlock, Implementation, InitializeResult, ProgressNotificationParam,
    ServerCapabilities,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData as McpError, RoleServer, ServerHandler, tool, tool_handler, tool_router};
use serde::Deserialize;
use serde::Serialize;
use tokio::sync::mpsc;

use crate::ops;
use crate::worker::{JobOutput, JobRequest, Worker};

/// How often a long tool call reports progress at most.
const PROGRESS_EVERY: Duration = Duration::from_millis(250);

/// `lookup` and `suggest` arguments.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct DictArgs {
    /// The word or phrase (1–200 characters): Chinese characters, pinyin with or without
    /// tones, Russian or English. For `suggest`, the beginning of a word.
    pub q: String,
    /// Treat `q` as this language and search only its dictionaries (default: detected).
    #[schemars(extend("enum" = ["zh", "en", "ru"]))]
    pub lang: Option<String>,
    /// Most results (1–50, default 10).
    pub limit: Option<u32>,
}

/// `translate` arguments.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct TranslateArgs {
    /// The text to translate (at most 10,000 characters).
    pub text: String,
    /// Target language.
    #[schemars(extend("enum" = ["zh", "en", "ru"]))]
    pub to: String,
    /// Source language (default: detected).
    #[schemars(extend("enum" = ["zh", "en", "ru"]))]
    pub from: Option<String>,
    /// An installed model id to use instead of the configured one.
    pub model: Option<String>,
}

/// `explain` arguments.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ExplainArgs {
    /// The word or short phrase (at most 100 characters).
    pub word: String,
    /// The sentence the word appeared in (at most 1,000 characters); makes the explanation
    /// fit this use.
    pub context: Option<String>,
    /// Language of the explanation (default: the user's setting).
    #[schemars(extend("enum" = ["zh", "en", "ru"]))]
    pub lang: Option<String>,
    /// Language of the word (default: detected).
    #[schemars(extend("enum" = ["zh", "en", "ru"]))]
    pub from: Option<String>,
    /// An installed model id to use instead of the configured one.
    pub model: Option<String>,
}

/// `check_text` arguments.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct CheckArgs {
    /// The text (at most 100,000 characters; 30,000 with `ai`, or 30,000 in the chosen sections
    /// or paragraphs). English; without `ai` also Russian or Chinese, where only the paragraphs
    /// are checked. An email may start with a line "Subject: …".
    pub text: String,
    /// What the text is for (default: proposed by the model when `ai` is true).
    #[schemars(extend("enum" = ["email", "request", "introduction", "announcement", "apology", "reply", "out_of_office", "report"]))]
    pub intent: Option<String>,
    /// Who reads it (default: the user's setting).
    #[schemars(extend("enum" = ["co_worker", "manager", "external", "general"]))]
    pub audience: Option<String>,
    /// Limits of an email or of a document (default: from the intent or the text).
    #[schemars(extend("enum" = ["email", "document"]))]
    pub profile: Option<String>,
    /// The main message comes late on purpose, as in bad news.
    pub indirect: Option<bool>,
    /// Also check missing parts, the main message, tone and grammar with the user's language
    /// model. Slow: up to a minute or more. Without it the answer is instant.
    pub ai: Option<bool>,
    /// An installed model id to use with `ai` instead of the configured one.
    pub model: Option<String>,
    /// Run only these checks, e.g. ["spelling", "grammar"] (names as in the findings).
    pub only: Option<Vec<String>>,
    /// Check only these sections, by number or heading, as list_sections gives them.
    pub sections: Option<Vec<SectionArg>>,
    /// Check only these paragraphs, by number or range such as "3-5", as text_structure gives
    /// them. Not together with `sections`.
    pub paragraphs: Option<Vec<ParagraphArg>>,
    /// How the text is written (default: markdown, which also fits plain text). Needed for Org
    /// text: a tool call has no file name.
    #[schemars(extend("enum" = ["plain", "markdown", "org"]))]
    pub format: Option<String>,
}

/// A section by its number or its heading.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(untagged)]
pub enum SectionArg {
    Number(usize),
    Heading(String),
}

/// A paragraph by its number, or a range such as "3-5".
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(untagged)]
pub enum ParagraphArg {
    Number(usize),
    Range(String),
}

/// `text_structure` arguments (specs/011-text-structure contracts/mcp-tools.md).
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct StructureArgs {
    /// The English, Russian or Chinese text (at most 100,000 characters).
    pub text: String,
    /// How the text is written (default: markdown, which also fits plain text). Needed for Org
    /// text: a tool call has no file name.
    #[schemars(extend("enum" = ["plain", "markdown", "org"]))]
    pub format: Option<String>,
}

/// `repair_text` arguments.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct RepairArgs {
    /// The raw English, Russian or Chinese text (at most 100,000 characters), with its line
    /// breaks as they are.
    pub text: String,
    /// How the text is written (default: markdown, which also fits plain text). Needed for Org
    /// text: a tool call has no file name.
    #[schemars(extend("enum" = ["plain", "markdown", "org"]))]
    pub format: Option<String>,
    /// Changes to leave out: ids from an earlier answer for the same text (e.g. "c12"), or
    /// kinds (e.g. "move_caption").
    pub refuse: Option<Vec<String>>,
}

/// `suggest_breaks` arguments.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct BreaksArgs {
    /// The English, Russian or Chinese text (at most 100,000 characters).
    pub text: String,
    /// How the text is written (default: markdown, which also fits plain text). Needed for Org
    /// text: a tool call has no file name.
    #[schemars(extend("enum" = ["plain", "markdown", "org"]))]
    pub format: Option<String>,
    /// Only the places in these paragraphs, by number or range such as "3-5", as
    /// text_structure gives them.
    pub paragraphs: Option<Vec<ParagraphArg>>,
}

/// `list_sections` arguments.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SectionsArgs {
    /// The English, Russian or Chinese text.
    pub text: String,
    /// How the text is written (default: markdown, which also fits plain text). Needed for Org
    /// text: a tool call has no file name.
    #[schemars(extend("enum" = ["plain", "markdown", "org"]))]
    pub format: Option<String>,
}

/// `suggest_wordings` arguments.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct WordingsArgs {
    /// The whole English text (at most 10,000 characters).
    pub text: String,
    /// The exact words to replace, copied from the text. The wordings replace the whole
    /// sentence around them.
    pub quote: String,
    /// What is wrong with them (at most 300 characters).
    pub problem: Option<String>,
    /// Who reads the text (default: the user's setting).
    #[schemars(extend("enum" = ["co_worker", "manager", "external", "general"]))]
    pub audience: Option<String>,
    /// How the text is written (default: markdown, which also fits plain text). Needed for Org
    /// text: a tool call has no file name.
    #[schemars(extend("enum" = ["plain", "markdown", "org"]))]
    pub format: Option<String>,
    /// An installed model id to use instead of the configured one.
    pub model: Option<String>,
}

/// `find_phrases` arguments (specs/009-phrase-finder contracts/mcp-tools.md).
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct PhraseArgs {
    /// An English word, an expression, or an idea in a few words (at most 200 characters).
    pub query: String,
    /// The sentence the word stands in (at most 500 characters): with ai, replacements that
    /// change nothing else in it.
    pub sentence: Option<String>,
    /// Only these kinds of result (default: all).
    #[schemars(extend("items" = {"enum": ["synonym", "bank", "phrasing", "idiom", "phrasal_verb", "saying"]}))]
    pub kinds: Option<Vec<String>>,
    /// Only results of this register.
    #[schemars(extend("enum" = ["formal", "neutral", "informal"]))]
    pub register: Option<String>,
    /// Also ask the user's language model for phrasings, idioms, phrasal verbs and sayings.
    /// Slow: seconds. Without it the answer is instant and needs no model.
    pub ai: Option<bool>,
    /// An installed model id to use with `ai` instead of the configured one.
    pub model: Option<String>,
}

/// The tool server: one per MCP session, all sharing one [`Worker`].
#[derive(Clone)]
pub struct Tools {
    worker: Worker,
    paths: Paths,
    write: WriteSettings,
    tool_router: ToolRouter<Self>,
}

#[tool_router]
impl Tools {
    pub fn new(worker: Worker, paths: Paths, write: WriteSettings) -> Self {
        Self {
            worker,
            paths,
            write,
            tool_router: Self::tool_router(),
        }
    }

    #[tool(
        description = "Look up a Chinese, English or Russian word in the user's offline \
                       dictionaries (CC-CEDICT, Wiktionary). Finds inflected forms (книгами → \
                       книга) and pinyin without tones (tushuguan → 图书馆). Fast; no model \
                       needed.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn lookup(
        &self,
        Parameters(a): Parameters<DictArgs>,
    ) -> Result<CallToolResult, McpError> {
        let r = match dict_params(a) {
            Ok(p) => ops::lookup(self.paths.clone(), p).await,
            Err(e) => Err(e),
        };
        Ok(answer(r, lookup_text))
    }

    #[tool(
        description = "Complete the beginning of a word from the user's offline dictionaries \
                       (headwords that start with it). Fast; no model needed.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn suggest(
        &self,
        Parameters(a): Parameters<DictArgs>,
    ) -> Result<CallToolResult, McpError> {
        let r = match dict_params(a) {
            Ok(p) => ops::suggest(self.paths.clone(), p).await,
            Err(e) => Err(e),
        };
        Ok(answer(r, suggest_text))
    }

    #[tool(
        description = "Translate text between Chinese, English and Russian with the user's own \
                       language model (offline, on this machine or the user's home server). \
                       Slow: seconds to minutes for long texts. Returns the translation and \
                       the model used.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn translate(
        &self,
        Parameters(a): Parameters<TranslateArgs>,
        ctx: RequestContext<RoleServer>,
    ) -> Result<CallToolResult, McpError> {
        let req = match translate_request(a) {
            Ok(r) => r,
            Err(e) => return Ok(failure(e)),
        };
        let r = self.generate(JobRequest::Translate(req), &ctx).await;
        Ok(answer(
            r.map(|o| match o {
                JobOutput::Translate(t) => t,
                _ => unreachable!("a translate job answers with a translation"),
            }),
            translate_text,
        ))
    }

    #[tool(
        description = "Explain a Chinese, English or Russian word, ideally in the sentence it \
                       appeared in: dictionary entries from the user's offline dictionaries, \
                       then an explanation by the user's own language model (lemma, part of \
                       speech, meaning in this sentence, senses, examples). Slow: seconds.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn explain(
        &self,
        Parameters(a): Parameters<ExplainArgs>,
        ctx: RequestContext<RoleServer>,
    ) -> Result<CallToolResult, McpError> {
        let req = match explain_request(a) {
            Ok(r) => r,
            Err(e) => return Ok(failure(e)),
        };
        let r = self.generate(JobRequest::Explain(req), &ctx).await;
        Ok(answer(
            r.map(|o| match o {
                JobOutput::Explain(e) => *e,
                _ => unreachable!("an explain job answers with an explanation"),
            }),
            explain_text,
        ))
    }

    #[tool(
        description = "Checks the user's own English text and explains what could be better: \
                       long or hard sentences, simpler words, fillers, passive, vague and harsh \
                       words, spelling and, with ai=true, missing parts, the main message, tone \
                       and grammar. In Russian and Chinese texts only too long paragraphs are \
                       found. It gives advice for the user to decide on; do not apply it \
                       without asking. Instant without ai. Long texts take minutes with ai; use \
                       only (for example [\"spelling\", \"grammar\"]), sections from \
                       list_sections or paragraphs from text_structure to make it shorter.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn check_text(
        &self,
        Parameters(a): Parameters<CheckArgs>,
        ctx: RequestContext<RoleServer>,
    ) -> Result<CallToolResult, McpError> {
        let req = match check_request(a) {
            Ok(r) => r,
            Err(e) => return Ok(failure(e)),
        };
        let (paths, write) = (self.paths.clone(), self.write.clone());
        let r = self
            .watched(&ctx, |events| async move {
                ops::WriteCheck::start(paths, write, req)
                    .await?
                    .run(&self.worker, None, move |e| {
                        let _ = events.send(e);
                    })
                    .await
            })
            .await;
        Ok(answer(r, check_text))
    }

    #[tool(
        description = "Lists the sections of the user's own text: number, heading and length, \
                       for the sections argument of check_text. Instant.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn list_sections(
        &self,
        Parameters(a): Parameters<SectionsArgs>,
    ) -> Result<CallToolResult, McpError> {
        let r = parsed("format", a.format).and_then(|format| {
            ops::sections(&offlinegloss_core::write::parts::SectionsRequest {
                text: a.text,
                format,
            })
        });
        Ok(answer(r, sections_text))
    }

    #[tool(
        description = "Lists the paragraphs of an English, Russian or Chinese text: number, \
                       length, first words and the heading above, for the paragraphs argument of \
                       check_text and suggest_breaks. Works without headings; where a text has \
                       no paragraphs they are assumed. Changes nothing. For Org text give \
                       format=org, because a tool call has no file name. Instant; no model.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn text_structure(
        &self,
        Parameters(a): Parameters<StructureArgs>,
    ) -> Result<CallToolResult, McpError> {
        let r = match parsed("format", a.format) {
            Ok(format) => {
                ops::text_structure(TextRequest {
                    text: a.text,
                    format,
                })
                .await
            }
            Err(e) => Err(e),
        };
        Ok(answer(r, structure_text))
    }

    #[tool(
        description = "Suggests a repaired version of raw English, Russian or Chinese text, such \
                       as OCR output: puts lines and split words together and takes out page \
                       numbers and noise. Changes no word; every change has an id and a reason, \
                       and refuse leaves changes out. It returns a suggestion and never changes a \
                       file: show the user what is doubtful before the text is used. For Org text \
                       give format=org, because a tool call has no file name. Instant; no model.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn repair_text(
        &self,
        Parameters(a): Parameters<RepairArgs>,
    ) -> Result<CallToolResult, McpError> {
        let r = match parsed("format", a.format) {
            Ok(format) => {
                let req = RepairRequest {
                    text: a.text,
                    format,
                    refuse: a.refuse.unwrap_or_default(),
                };
                ops::text_repair(self.paths.clone(), req).await
            }
            Err(e) => Err(e),
        };
        Ok(answer(r, repair_text))
    }

    #[tool(
        description = "Suggests where new paragraphs could start in an English, Russian or \
                       Chinese text: in text without blank lines and in paragraphs that are too \
                       long, each place with its reason. They are suggestions for the user to \
                       accept or skip; no text or file is changed. For Org text give format=org, \
                       because a tool call has no file name. Instant; no model.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn suggest_breaks(
        &self,
        Parameters(a): Parameters<BreaksArgs>,
    ) -> Result<CallToolResult, McpError> {
        let r = match breaks_request(a) {
            Ok(req) => ops::text_breaks(self.write.clone(), req).await,
            Err(e) => Err(e),
        };
        Ok(answer(r, breaks_text))
    }

    #[tool(
        description = "Suggests up to three other wordings for one sentence of the user's own \
                       English text, with the user's own language model. Facts that only the user \
                       knows appear as [placeholders]. They are suggestions for the user to \
                       choose from; do not apply them without asking. Slow: seconds.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn suggest_wordings(
        &self,
        Parameters(a): Parameters<WordingsArgs>,
        ctx: RequestContext<RoleServer>,
    ) -> Result<CallToolResult, McpError> {
        let req = match self.wordings_request(a) {
            Ok(r) => r,
            Err(e) => return Ok(failure(e)),
        };
        let r = self.generate(JobRequest::Wordings(req), &ctx).await;
        Ok(answer(
            r.map(|o| match o {
                JobOutput::Wordings(w) => *w,
                _ => unreachable!("a wordings job answers with wordings"),
            }),
            wordings_text,
        ))
    }

    #[tool(
        description = "Finds other ways to say a word or an idea in English: synonyms, phrases \
                       by purpose, and with ai=true phrasings, idioms, phrasal verbs and \
                       sayings. Offer the results to the user; do not rewrite their text with \
                       them without asking.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn find_phrases(
        &self,
        Parameters(a): Parameters<PhraseArgs>,
        ctx: RequestContext<RoleServer>,
    ) -> Result<CallToolResult, McpError> {
        let q = match phrase_query(a) {
            Ok(q) => q,
            Err(e) => return Ok(failure(e)),
        };
        let paths = self.paths.clone();
        let r = self
            .watched(&ctx, |events| async move {
                ops::PhraseSearch::start(paths, q)
                    .await?
                    .run(&self.worker, None, move |e| {
                        let _ = events.send(e);
                    })
                    .await
            })
            .await;
        Ok(answer(r, phrases_text))
    }

    #[tool(
        description = "What this OfflineGloss offers: engine, models with their roles, \
                       languages, installed dictionaries and operations.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn info(&self) -> Result<CallToolResult, McpError> {
        Ok(answer(ops::info(&self.worker).await, info_text))
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for Tools {
    fn get_info(&self) -> InitializeResult {
        InitializeResult::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new(
                "offlinegloss",
                env!("CARGO_PKG_VERSION"),
            ))
            .with_instructions(
                "OfflineGloss: the user's offline dictionaries (Chinese, English, Russian) and \
                 their own language model for translations and word explanations, and advice on \
                 the user's own English texts, and other ways to say something in English. For \
                 texts in all three languages: their paragraphs, repair of raw OCR text, and \
                 places for new paragraphs. Use lookup, suggest, check_text, find_phrases, \
                 text_structure, repair_text and suggest_breaks freely; translate, explain, \
                 suggest_wordings, and check_text and find_phrases with ai take seconds or \
                 longer.",
            )
    }
}

impl Tools {
    /// Runs a generation on the worker: waits for the model like an HTTP request (then
    /// `busy`).
    async fn generate(
        &self,
        job: JobRequest,
        ctx: &RequestContext<RoleServer>,
    ) -> Result<JobOutput, ApiError> {
        self.watched(ctx, |events| async move {
            let on_event = move |e| {
                let _ = events.send(e);
            };
            self.worker.submit(job).await?.finish(on_event).await
        })
        .await
    }

    /// Waits for `work`, reports the events it sends as progress when the host gave a
    /// progress token, and drops it when the host cancels the call, which cancels its job
    /// (research R3).
    async fn watched<T, F>(
        &self,
        ctx: &RequestContext<RoleServer>,
        work: impl FnOnce(mpsc::UnboundedSender<StreamEvent>) -> F,
    ) -> Result<T, ApiError>
    where
        F: Future<Output = Result<T, ApiError>>,
    {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let work = work(tx);
        tokio::pin!(work);
        let mut progress = Progress::default();
        loop {
            tokio::select! {
                biased;
                () = ctx.ct.cancelled() => {
                    return Err(ApiError::new(ErrorCode::Cancelled, "cancelled by the client"));
                }
                Some(ev) = rx.recv() => progress.report(ctx, &ev).await,
                r = &mut work => {
                    while let Ok(ev) = rx.try_recv() {
                        progress.report(ctx, &ev).await;
                    }
                    return r;
                }
            }
        }
    }

    fn wordings_request(&self, a: WordingsArgs) -> Result<WordingsRequest, ApiError> {
        validate_text(&a.text).map_err(|e| prefixed("text", &e))?;
        let place = wording::find_quote(&a.text, &a.quote).ok_or_else(|| {
            ApiError::new(
                ErrorCode::InvalidInput,
                "quote: these words are not in the text; copy them exactly",
            )
        })?;
        let req = WordingsRequest {
            start: place.start,
            end: place.end,
            problem: a.problem,
            needs_fact: false,
            // The model may run on a server with other settings.
            audience: Some(parsed("audience", a.audience)?.unwrap_or(self.write.audience)),
            format: parsed("format", a.format)?,
            model: a.model,
            stream: false,
            text: a.text,
        };
        ops::check_wordings(&req)?;
        Ok(req)
    }
}

/// Progress messages from stream events, at most every [`PROGRESS_EVERY`].
#[derive(Default)]
struct Progress {
    steps: f64,
    last: Option<Instant>,
    /// The last message sent.
    sent: Option<String>,
    chars: usize,
}

impl Progress {
    async fn report(&mut self, ctx: &RequestContext<RoleServer>, ev: &StreamEvent) {
        if let Some(token) = ctx.meta.get_progress_token()
            && let Some(message) = self.on(ev)
        {
            let p = ProgressNotificationParam::new(token, self.steps).with_message(message);
            let _ = ctx.peer.notify_progress(p).await;
        }
    }

    fn on(&mut self, ev: &StreamEvent) -> Option<String> {
        let message = match ev {
            StreamEvent::Status(s) => match (s.state, s.progress) {
                (LoadState::Loading, Some(p)) => {
                    format!("loading {} ({:.0}%)", s.model, p * 100.0)
                }
                (LoadState::Loading, None) => format!("loading {}", s.model),
                _ => format!("{} loaded", s.model),
            },
            StreamEvent::Meta(m) => format!("using {}", m.model),
            StreamEvent::Dictionary(_) => "dictionary entries found".into(),
            StreamEvent::Delta(d) => {
                self.chars += d.text.chars().count();
                format!("{} characters translated", self.chars)
            }
            StreamEvent::Findings(f) => format!("{} checked", f.check),
            StreamEvent::Phrases(p) => format!(
                "{} results found offline",
                p.groups.iter().map(|g| g.results.len()).sum::<usize>()
            ),
            StreamEvent::Plan(p) => format!(
                "{} requests to the model, about {} min",
                p.requests,
                p.estimate_secs.div_ceil(60)
            ),
            StreamEvent::Progress(p) => format!(
                "{} of {} requests ({}), about {} min left",
                p.done,
                p.requests,
                p.check,
                p.remaining_secs.div_ceil(60)
            ),
        };
        // Load progress and text arrive many times a second: at most one message per
        // PROGRESS_EVERY, never the same one twice. The others always go out.
        let frequent = matches!(ev, StreamEvent::Delta(_))
            || matches!(ev, StreamEvent::Status(s) if s.state == LoadState::Loading);
        let due = !frequent
            || (self.last.is_none_or(|t| t.elapsed() >= PROGRESS_EVERY)
                && self.sent.as_deref() != Some(message.as_str()));
        if !due {
            return None;
        }
        self.steps += 1.0;
        self.last = Some(Instant::now());
        self.sent = Some(message.clone());
        Some(message)
    }
}

// ------------------------------------------------------------------ arguments

fn lang(field: &str, v: Option<String>) -> Result<Option<Lang>, ApiError> {
    v.filter(|s| !s.is_empty())
        .map(|s| {
            s.parse::<Lang>().map_err(|_| {
                ApiError::new(
                    ErrorCode::InvalidInput,
                    format!("{field}: unknown language '{s}' (use zh, en or ru)"),
                )
            })
        })
        .transpose()
}

fn dict_params(a: DictArgs) -> Result<LookupParams, ApiError> {
    Ok(LookupParams {
        lang: lang("lang", a.lang)?,
        q: a.q,
        limit: a.limit,
    })
}

fn translate_request(a: TranslateArgs) -> Result<TranslateApiRequest, ApiError> {
    let to = lang("to", Some(a.to))?.ok_or_else(|| {
        ApiError::new(ErrorCode::InvalidInput, "to: the target language is needed")
    })?;
    let req = TranslateApiRequest {
        to: Some(to),
        from: lang("from", a.from)?,
        text: a.text,
        model: a.model,
        stream: false,
    };
    translate::validate_text(&req.text).map_err(|e| prefixed("text", &e))?;
    Ok(req)
}

fn explain_request(a: ExplainArgs) -> Result<ExplainApiRequest, ApiError> {
    let req = ExplainApiRequest {
        lang: lang("lang", a.lang)?,
        from: lang("from", a.from)?,
        word: a.word,
        context: a.context,
        model: a.model,
        stream: false,
    };
    explain::validate(&req.word, req.context.as_deref())
        .map_err(|e| offlinegloss_core::api::core_api_error(&e))?;
    Ok(req)
}

/// An optional argument with fixed values.
fn parsed<T: std::str::FromStr<Err = String>>(
    field: &str,
    v: Option<String>,
) -> Result<Option<T>, ApiError> {
    v.filter(|s| !s.is_empty())
        .map(|s| {
            s.parse()
                .map_err(|e| ApiError::new(ErrorCode::InvalidInput, format!("{field}: {e}")))
        })
        .transpose()
}

/// Paragraphs by number or range.
fn paragraph_choices(v: Option<Vec<ParagraphArg>>) -> Result<Vec<ParagraphChoice>, ApiError> {
    v.unwrap_or_default()
        .into_iter()
        .map(|p| match p {
            ParagraphArg::Number(n) => Ok(ParagraphChoice { first: n, last: n }),
            ParagraphArg::Range(s) => s
                .parse()
                .map_err(|e| ApiError::new(ErrorCode::InvalidInput, format!("paragraphs: {e}"))),
        })
        .collect()
}

fn breaks_request(a: BreaksArgs) -> Result<BreaksRequest, ApiError> {
    Ok(BreaksRequest {
        text: a.text,
        format: parsed("format", a.format)?,
        paragraphs: paragraph_choices(a.paragraphs)?,
    })
}

fn check_request(a: CheckArgs) -> Result<CheckRequest, ApiError> {
    let format: Option<Format> = parsed("format", a.format)?;
    let ok = if a.ai.unwrap_or_default() {
        validate_text(&a.text)
    } else {
        language_of(&a.text, format.unwrap_or_default()).map(|_| ())
    };
    ok.map_err(|e| prefixed("text", &e))?;
    let mut parts = vec![Part::Rules];
    if a.ai.unwrap_or_default() {
        parts.push(Part::Model);
    }
    let only = match a.only {
        None => None,
        Some(names) => Some(
            names
                .into_iter()
                .map(|n| parsed("only", Some(n)).map(Option::unwrap))
                .collect::<Result<Vec<Category>, _>>()?,
        ),
    };
    let sections = a
        .sections
        .unwrap_or_default()
        .into_iter()
        .map(|s| match s {
            SectionArg::Number(n) => SectionRef::Number(n),
            SectionArg::Heading(h) => SectionRef::Heading(h),
        })
        .collect();
    Ok(CheckRequest {
        intent: parsed("intent", a.intent)?,
        audience: parsed("audience", a.audience)?,
        profile: parsed("profile", a.profile)?,
        indirect: a.indirect.unwrap_or_default(),
        parts,
        model: a.model,
        only,
        sections,
        paragraphs: paragraph_choices(a.paragraphs)?,
        format,
        ..CheckRequest::new(a.text)
    })
}

fn phrase_query(a: PhraseArgs) -> Result<PhraseQuery, ApiError> {
    let kinds = a
        .kinds
        .unwrap_or_default()
        .into_iter()
        .map(|k| {
            let name = k.replace('-', "_");
            phrase::Kind::ALL
                .into_iter()
                .find(|x| x.as_str() == name)
                .ok_or_else(|| {
                    ApiError::new(
                        ErrorCode::InvalidInput,
                        format!(
                            "kinds: unknown kind '{k}' (use synonym, bank, phrasing, idiom, \
                             phrasal_verb or saying)"
                        ),
                    )
                })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let register = a
        .register
        .filter(|s| !s.is_empty())
        .map(|r| {
            phrase::Register::parse(&r).ok_or_else(|| {
                ApiError::new(
                    ErrorCode::InvalidInput,
                    "register: use formal, neutral or informal",
                )
            })
        })
        .transpose()?;
    let mut parts = vec![phrase::Part::Offline];
    if a.ai.unwrap_or_default() {
        parts.push(phrase::Part::Model);
    }
    Ok(PhraseQuery {
        sentence: a.sentence,
        kinds,
        register,
        parts,
        model: a.model,
        ..PhraseQuery::new(a.query)
    })
}

/// A core validation error with the argument it is about in front.
fn prefixed(field: &str, e: &offlinegloss_core::CoreError) -> ApiError {
    let a = offlinegloss_core::api::core_api_error(e);
    ApiError {
        message: format!("{field}: {}", a.message),
        ..a
    }
}

// ------------------------------------------------------------------ results

/// `structuredContent` = the API response, plus its text rendering; or an error result.
fn answer<T: Serialize>(r: Result<T, ApiError>, text: fn(&T) -> String) -> CallToolResult {
    match r {
        Ok(v) => {
            let mut res = CallToolResult::success(vec![ContentBlock::text(text(&v))]);
            res.structured_content =
                Some(serde_json::to_value(&v).expect("API responses serialize"));
            res
        }
        Err(e) => failure(e),
    }
}

/// An error result: `isError`, `{"error": {code, message}}` and the message as text
/// (FR-023).
pub fn failure(e: ApiError) -> CallToolResult {
    let mut res = CallToolResult::error(vec![ContentBlock::text(format!(
        "error ({}): {}",
        e.code.as_str(),
        e.message
    ))]);
    res.structured_content =
        Some(serde_json::to_value(ErrorBody { error: e }).expect("errors serialize"));
    res
}

/// Dictionary entries as `offlinegloss lookup` prints them, without colors.
fn entries_text(hits: &[EntryHit]) -> String {
    let mut out = String::new();
    let mut forms = Vec::new();
    for h in hits {
        if let MatchKind::Form { form, tags } = &h.matched {
            let line = match tags {
                Some(t) => format!("{form} → {}  ({t})", h.entry.headword),
                None => format!("{form} → {}", h.entry.headword),
            };
            if !forms.contains(&line) {
                out.push_str(&line);
                out.push('\n');
                forms.push(line);
            }
        }
    }
    let mut current: Option<&str> = None;
    for h in hits {
        if current != Some(h.dict_id.as_str()) {
            out.push_str(&format!("── {} ──\n", h.dict_name));
            current = Some(&h.dict_id);
        }
        let text = entry_to_text(&h.entry);
        out.push_str(text.trim_end());
        out.push('\n');
    }
    out
}

fn lookup_text(r: &LookupResult) -> String {
    if r.hits.is_empty() {
        let mut s = format!(
            "No entries for '{}' in the installed dictionaries.",
            r.query
        );
        if !r.suggestions.is_empty() {
            s.push_str(&format!(" Did you mean: {}?", r.suggestions.join(", ")));
        }
        return s;
    }
    entries_text(&r.hits).trim_end().to_owned()
}

fn suggest_text(r: &SuggestResult) -> String {
    if r.suggestions.is_empty() {
        format!("No words start with '{}'.", r.prefix)
    } else {
        r.suggestions.join("\n")
    }
}

fn translate_text(t: &TranslateResult) -> String {
    format!("{}\n\n({}, {})", t.text, t.model, t.model_reason)
}

fn explain_text(r: &ExplainResult) -> String {
    let x = &r.explanation;
    let mut out = if x.dictionary.is_empty() {
        "Not in installed dictionaries.\n".to_owned()
    } else {
        entries_text(&x.dictionary)
    };
    out.push_str(&format!("── AI explanation ({}) ──\n", x.model_id));
    match &x.body {
        ExplanationBody::Structured(s) => {
            out.push_str(&format!("{} ({})", s.lemma, s.pos));
            if let Some(p) = &s.pronunciation {
                out.push_str(&format!("  {p}"));
            }
            out.push('\n');
            if let Some(m) = &s.meaning_in_context {
                out.push_str(&format!("In this sentence: {m}\n"));
            }
            out.push_str("Senses:\n");
            for (i, sense) in s.senses.iter().enumerate() {
                out.push_str(&format!("  {}. {sense}\n", i + 1));
            }
            if !s.examples.is_empty() {
                out.push_str("Examples:\n");
                for e in &s.examples {
                    out.push_str(&format!("  {} — {}\n", e.source, e.translation));
                }
            }
            if let Some(n) = s.notes.as_deref().filter(|n| !n.is_empty()) {
                out.push_str(&format!("Notes: {n}\n"));
            }
        }
        ExplanationBody::Unstructured { text } => {
            out.push_str("(unstructured answer)\n");
            out.push_str(text);
            out.push('\n');
        }
    }
    if !x.backed_by_dictionary {
        out.push_str("(not backed by a dictionary)\n");
    }
    out.trim_end().to_owned()
}

const RAW_NOTE: &str =
    "This looks like raw OCR text; repair_text can put its lines and words together.\n";

/// One line per paragraph, with the headings between them.
fn structure_text(r: &StructureResult) -> String {
    let mut out = String::new();
    let mut headings = r.headings.iter().peekable();
    for p in &r.paragraphs {
        while let Some(h) = headings.next_if(|h| h.start < p.start) {
            out.push_str(&format!("{}\n", h.text));
        }
        let size = match p.kind {
            ParagraphKind::Paragraph => format!("{} characters", p.chars),
            ParagraphKind::List => format!("list, {} items", p.sentences),
            ParagraphKind::Quotation => "quotation".into(),
        };
        let mark = if p.assumed { " ~" } else { "" };
        out.push_str(&format!(
            "  {}{mark}  {size}  {}\n",
            p.number, p.first_words
        ));
    }
    headings.for_each(|h| out.push_str(&format!("{}\n", h.text)));
    if r.paragraphs.iter().any(|p| p.assumed) {
        out.push_str("~ no blank lines in this part; the paragraphs are assumed\n");
    }
    if r.looks_raw {
        out.push_str(RAW_NOTE);
    }
    out.push_str(&format!(
        "\nParagraphs: {} · headings: {} · language: {}",
        r.paragraphs.len(),
        r.headings.len(),
        r.lang
    ));
    out
}

/// The repaired text, then the counts and the doubtful places.
fn repair_text(r: &RepairResult) -> String {
    let mut out = r.text.trim_end().to_owned();
    out.push_str("\n\n---\n");
    if r.nothing_to_do {
        out.push_str("This text needs no repair.");
        return out;
    }
    let counts: Vec<String> = r
        .counts
        .iter()
        .map(|(k, n)| format!("{}: {n}", k.as_str()))
        .collect();
    out.push_str(&match counts.is_empty() {
        true => "No changes: all of them were refused.".to_owned(),
        false => format!("Changes: {}", counts.join(", ")),
    });
    for c in r.changes.iter().filter(|c| !c.certain) {
        out.push_str(&format!(
            "\nDoubtful: {} (line {}, {}) “{}”",
            c.id,
            c.line,
            c.kind.as_str(),
            c.before
        ));
        if !c.after.is_empty() && c.after != c.before {
            out.push_str(&format!(" → “{}”", c.after));
        }
        out.push_str(&format!(": {}", c.reason));
    }
    for d in &r.doubtful_lines {
        out.push_str(&format!(
            "\nIn doubt, kept: line {} “{}”: {}",
            d.line, d.text, d.reason
        ));
    }
    out
}

fn breaks_text(r: &BreaksResult) -> String {
    if r.breaks.is_empty() {
        return "No place for a new paragraph: every paragraph is short enough.".to_owned();
    }
    r.breaks
        .iter()
        .map(|b| {
            format!(
                "{}  before “{}” (paragraph {}): {}",
                b.id, b.quote, b.paragraph, b.reason
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Characters shown of a paragraph that is quoted as a whole.
const PARAGRAPH_QUOTE: usize = 80;

/// The numbered findings and the summary line.
fn check_text(r: &CheckResult) -> String {
    let mut out = String::new();
    for (i, f) in r.findings.iter().enumerate() {
        out.push_str(&format!("{}. {}", i + 1, f.category.label()));
        if let Some(p) = f.places.first() {
            let more = match f.places.len() {
                1 => String::new(),
                n => format!(" (+{} more)", n - 1),
            };
            let mut quote = p.quote.split_whitespace().collect::<Vec<_>>().join(" ");
            // Of a whole paragraph the beginning says which one it is.
            if f.rule == "long_paragraph" && quote.chars().count() > PARAGRAPH_QUOTE {
                quote = quote.chars().take(PARAGRAPH_QUOTE).collect::<String>() + "…";
            }
            out.push_str(&format!(" “{quote}”{more}"));
        }
        if let Some(n) = f.paragraph {
            out.push_str(&match &f.heading {
                Some(h) => format!(" (paragraph {n}, under “{h}”)"),
                None => format!(" (paragraph {n})"),
            });
        }
        out.push_str(&format!(": {}", f.reason));
        for b in &f.breaks {
            out.push_str(&format!(" {}", b.advice()));
        }
        if !f.suggestions.is_empty() {
            out.push_str(&format!(" Suggestions: {}", f.suggestions.join(" | ")));
        }
        out.push('\n');
    }
    if out.is_empty() {
        out.push_str("Nothing found.\n");
    }
    for s in &r.summary.skipped {
        out.push_str(&format!("Not checked: {} ({})\n", s.check, s.reason));
    }
    for n in r.summary.not_run.iter().filter(|n| n.reason != "language") {
        out.push_str(&format!("Not run: {} ({})\n", n.check, n.reason));
    }
    for n in &r.summary.not_read {
        let place = match n.paragraph {
            Some(p) => format!("paragraph {p}"),
            None => format!("section {} \"{}\"", n.number, n.heading),
        };
        out.push_str(&format!(
            "Not read: {} in {place} ({})\n",
            n.check, n.reason
        ));
    }
    if r.summary.lang.is_some() {
        out.push_str(&format!("{PARAGRAPHS_ONLY}\n"));
    }
    if r.summary.looks_raw {
        out.push_str(RAW_NOTE);
    }
    if let Some(e) = r.model.as_ref().and_then(|m| m.error.as_ref()) {
        out.push_str(&format!("The AI check failed: {}\n", e.message));
    }
    let s = &r.summary;
    out.push_str(&format!(
        "\nFindings: {} · sentences: {} · words: {}",
        r.findings.len(),
        s.sentences,
        s.words,
    ));
    // The grade is a formula for English.
    match &s.lang {
        Some(l) => out.push_str(&format!(" · language: {l}")),
        None => out.push_str(&format!(" · grade: {:.0}", s.grade)),
    }
    out.push_str(&format!(" · profile: {}", r.profile.as_str()));
    if !s.off.is_empty() {
        out.push_str(&format!(" · off: {}", Category::labels(&s.off)));
    }
    out
}

fn sections_text(r: &offlinegloss_core::write::parts::SectionsResult) -> String {
    let mut out: String = r
        .sections
        .iter()
        .map(|s| {
            let heading = if s.number == 0 {
                "(before the first heading)"
            } else {
                &s.heading
            };
            format!("{}  {heading}  {}\n", s.number, s.chars)
        })
        .collect();
    out.push_str(&format!("{} characters", r.chars));
    out
}

/// One line per result, `text — register — meaning`, grouped by kind.
fn phrases_text(r: &PhraseResult) -> String {
    let mut out = String::new();
    if let Some(b) = &r.base_form {
        out.push_str(&format!("(results for the base form \"{b}\")\n"));
    }
    let mut last: Option<phrase::Kind> = None;
    for g in &r.groups {
        if last != Some(g.kind) {
            if last.is_some() {
                out.push('\n');
            }
            out.push_str(&format!("{}:\n", g.kind.as_str().replace('_', " ")));
            last = Some(g.kind);
        }
        let about = [g.pos.as_deref(), g.meaning.as_deref()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(", ");
        let about = match &g.function {
            Some(f) => f.name.clone(),
            None => about,
        };
        if !about.is_empty() {
            out.push_str(&format!("  [{about}]\n"));
        }
        for i in &g.results {
            let mut line = format!("- {} — {}", i.text, i.register.as_str());
            if let Some(m) = &i.meaning {
                line.push_str(&format!(" — {m}"));
            }
            if i.confirmed == Some(false) {
                line.push_str(" (not confirmed)");
            }
            if !i.also.is_empty() {
                line.push_str(&format!(" (also in the dictionary: {})", i.also.join("; ")));
            }
            if let Some(s) = &i.sentence {
                line.push_str(&format!(" — \"{s}\""));
            }
            out.push_str(&line);
            out.push('\n');
        }
    }
    if r.groups.is_empty() {
        out.push_str("Nothing found.\n");
    }
    for s in &r.skipped {
        out.push_str(&format!("not checked: {} ({})\n", s.check, s.reason));
    }
    if let Some(m) = &r.model
        && let Some(e) = &m.error
    {
        out.push_str(&format!("the model part failed: {}\n", e.message));
    }
    out.trim_end().to_owned()
}

fn wordings_text(w: &WordingsResult) -> String {
    if w.suggestions.is_empty() {
        "No better wording found.".to_owned()
    } else {
        w.suggestions.join("\n")
    }
}

fn info_text(i: &ServerInfo) -> String {
    let b = &i.backend;
    let list = |v: Vec<String>| {
        if v.is_empty() {
            "none".to_owned()
        } else {
            v.join(", ")
        }
    };
    let models = b
        .models
        .iter()
        .map(|m| {
            let roles: Vec<&str> = m
                .roles
                .iter()
                .map(|r| r.strip_prefix("lang:").unwrap_or(r))
                .collect();
            if roles.is_empty() {
                m.id.clone()
            } else {
                format!("{} ({})", m.id, roles.join(", "))
            }
        })
        .collect();
    format!(
        "OfflineGloss {} (API v{})\nEngine: {}\nModels: {}\nDictionaries: {}",
        i.server_version,
        i.api_version,
        b.engine.kind,
        list(models),
        list(b.dictionaries.iter().map(|d| d.id.clone()).collect())
    )
}

/// Serves the tools on stdin/stdout until stdin closes (`offlinegloss mcp`). Generations
/// run on their own [`Worker`] over `backend`, one at a time. Nothing but the protocol is
/// written to stdout.
pub async fn serve_stdio(
    backend: std::sync::Arc<dyn offlinegloss_core::backend::Backend>,
    paths: Paths,
    worker: crate::WorkerConfig,
    write: WriteSettings,
) -> Result<(), String> {
    use rmcp::ServiceExt;
    let worker = Worker::start(backend, worker);
    let tools = Tools::new(worker.clone(), paths, write);
    let result = match tools.serve(rmcp::transport::stdio()).await {
        Ok(service) => service
            .waiting()
            .await
            .map(|_| ())
            .map_err(|e| e.to_string()),
        Err(e) => Err(e.to_string()),
    };
    worker.shutdown();
    result
}

#[cfg(test)]
mod tests {
    use offlinegloss_core::api::{DeltaEvent, StatusEvent};

    use super::*;

    fn loading(p: f32) -> StreamEvent {
        StreamEvent::Status(StatusEvent {
            state: LoadState::Loading,
            model: "m".into(),
            progress: Some(p),
        })
    }

    #[test]
    fn progress_is_throttled() {
        let mut p = Progress::default();
        assert_eq!(p.on(&loading(0.0)).as_deref(), Some("loading m (0%)"));
        // Within 250 ms: dropped, whatever the value.
        assert_eq!(p.on(&loading(0.5)), None);
        let delta = StreamEvent::Delta(DeltaEvent { text: "ab".into() });
        assert_eq!(p.on(&delta), None);
        // Status changes always go out.
        let loaded = StreamEvent::Status(StatusEvent {
            state: LoadState::Loaded,
            model: "m".into(),
            progress: None,
        });
        assert_eq!(p.on(&loaded).as_deref(), Some("m loaded"));
        assert_eq!(p.steps, 2.0);
        p.last = Some(Instant::now() - PROGRESS_EVERY);
        assert_eq!(p.on(&delta).as_deref(), Some("4 characters translated"));
        // The same message again is not repeated.
        p.last = Some(Instant::now() - PROGRESS_EVERY);
        assert_eq!(p.on(&loading(0.0)).as_deref(), Some("loading m (0%)"));
        p.last = Some(Instant::now() - PROGRESS_EVERY);
        assert_eq!(p.on(&loading(0.001)), None);
    }
}
