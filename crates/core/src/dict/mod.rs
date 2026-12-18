//! Dictionary domain types (data-model.md §6). Their serde form is the CLI
//! `--json` contract (contracts/cli.md) and the future server wire format.

pub mod activate;
pub mod catalog;
pub mod install;
pub mod lookup;
pub mod ogdict;
pub mod registry;
pub mod render;
pub mod stardict;

use serde::{Deserialize, Serialize};

use crate::lang::Lang;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Example {
    pub text: String,
    #[serde(default)]
    pub translation: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sense {
    pub gloss: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub examples: Vec<Example>,
    /// Thesauri only: other words for this sense (specs/009-phrase-finder data-model.md §3
    /// Sense.synonyms). Never written when empty, so dictionary files are unchanged.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub synonyms: Vec<Synonym>,
}

/// One word of a thesaurus sense, with the register marks the build found for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Synonym {
    /// The word or expression.
    pub w: String,
    /// `formal` or `informal`, when every current sense of the word agrees.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r: Option<String>,
    /// Other marks: `dated`, `offensive`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub l: Vec<String>,
}

/// Entry body; serialized with a `format` tag (`structured` | `html` | `text`),
/// matching data-model.md Entries.body_format.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "format", rename_all = "lowercase")]
pub enum EntryBody {
    Structured {
        senses: Vec<Sense>,
        #[serde(default)]
        notes: Option<String>,
    },
    Html {
        content: String,
    },
    Text {
        content: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub headword: String,
    #[serde(default)]
    pub variants: Vec<String>,
    #[serde(default)]
    pub pron: Option<String>,
    #[serde(default)]
    pub pos: Option<String>,
    pub body: EntryBody,
}

/// How a query matched an entry, in priority order (spec FR-002).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum MatchKind {
    Exact,
    Normalized,
    Variant,
    Form { form: String, tags: Option<String> },
    Pinyin,
    Prefix,
}

impl MatchKind {
    /// Lower is better.
    pub fn rank(&self) -> u8 {
        match self {
            MatchKind::Exact => 0,
            MatchKind::Normalized => 1,
            MatchKind::Variant => 2,
            MatchKind::Form { .. } => 3,
            MatchKind::Pinyin => 4,
            MatchKind::Prefix => 5,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EntryHit {
    pub dict_id: String,
    pub dict_name: String,
    pub matched: MatchKind,
    pub entry: Entry,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LookupQuery {
    pub text: String,
    /// Forces the query language and restricts search to dictionaries with this source language.
    pub lang: Option<Lang>,
    pub limit: usize,
    /// Restrict to these dictionary ids (empty = all enabled).
    pub dicts: Vec<String>,
}

impl LookupQuery {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            lang: None,
            limit: 20,
            dicts: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LookupResult {
    pub query: String,
    pub detected_lang: Option<Lang>,
    pub hits: Vec<EntryHit>,
    /// Filled only when `hits` is empty.
    pub suggestions: Vec<String>,
}
