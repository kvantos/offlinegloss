//! The writing evaluation set (research R10): synthetic texts with planted problems. The
//! expected rule findings are checked in CI; scoring a model comes with `eval --only write`.

use serde::{Deserialize, Serialize};

use super::intent::{Audience, Intent};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Set {
    /// Prompts are tuned on these.
    Dev,
    HeldOut,
}

/// A rule finding a person would expect.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Expected {
    pub rule: String,
    /// The first words of its place; empty = the whole text.
    pub at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct EvalText {
    pub id: String,
    pub set: Set,
    pub intent: Intent,
    pub audience: Audience,
    /// Names of required parts the text does not have.
    pub missing: Vec<String>,
    pub tone_fits: bool,
    pub main_message_early: bool,
    /// Reports: sections that say the same.
    #[serde(default)]
    pub overlap: Option<bool>,
    /// Whether a note about contractions is expected.
    #[serde(default)]
    pub contractions: bool,
    pub rules: Vec<Expected>,
    pub text: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct WriteEvalSet {
    pub version: u32,
    pub texts: Vec<EvalText>,
}

pub fn eval_set() -> WriteEvalSet {
    serde_json::from_str(include_str!("eval_write_v1.json")).expect("built-in writing set")
}
