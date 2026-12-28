//! Limits per kind of text and the `[write]` settings (data-model.md §4, contracts/cli.md
//! "Settings").

use serde::{Deserialize, Serialize};

use super::Category;
use super::intent::{Audience, Intent};
use super::text;
use crate::structure::Limit;
use crate::{CoreError, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Profile {
    Email,
    Document,
}

impl Profile {
    pub fn as_str(self) -> &'static str {
        match self {
            Profile::Email => "email",
            Profile::Document => "document",
        }
    }
}

impl ProfileChoice {
    pub fn as_str(self) -> &'static str {
        match self {
            ProfileChoice::Auto => "auto",
            ProfileChoice::Email => "email",
            ProfileChoice::Document => "document",
        }
    }
}

impl std::str::FromStr for ProfileChoice {
    type Err = String;
    fn from_str(s: &str) -> std::result::Result<Self, String> {
        [Self::Auto, Self::Email, Self::Document]
            .into_iter()
            .find(|p| p.as_str() == s)
            .ok_or_else(|| "expected auto, email or document".into())
    }
}

impl std::str::FromStr for Profile {
    type Err = String;
    fn from_str(s: &str) -> std::result::Result<Self, String> {
        match s {
            "email" => Ok(Profile::Email),
            "document" => Ok(Profile::Document),
            _ => Err(format!(
                "unknown profile '{s}' (expected email or document)"
            )),
        }
    }
}

/// `write.profile`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProfileChoice {
    /// By the intent, else by the text.
    #[default]
    Auto,
    Email,
    Document,
}

/// The limits of one profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub sentence_words: u32,
    pub hard_words: u32,
    /// 0 = no limit.
    pub paragraph_sentences: u32,
    /// 0 = no limit (specs/011-text-structure R6).
    pub paragraph_words: u32,
    /// 0 = no limit.
    pub body_sentences: u32,
    pub grade: u32,
}

impl Limits {
    pub const EMAIL: Limits = Limits {
        sentence_words: 20,
        hard_words: 30,
        paragraph_sentences: 5,
        paragraph_words: 0,
        body_sentences: 5,
        grade: 8,
    };
    pub const DOCUMENT: Limits = Limits {
        sentence_words: 25,
        hard_words: 35,
        paragraph_sentences: 0,
        paragraph_words: 200,
        body_sentences: 0,
        grade: 10,
    };
}

/// Limits the user has changed; the others keep their starting values.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LimitSettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sentence_words: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hard_words: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paragraph_sentences: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paragraph_words: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body_sentences: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grade: Option<u32>,
}

impl Limits {
    /// How long a paragraph may be.
    pub fn paragraph(self) -> Limit {
        Limit {
            sentences: self.paragraph_sentences as usize,
            words: self.paragraph_words as usize,
        }
    }

    /// The limit called `name` in the settings.
    pub fn get(&self, name: &str) -> Option<u32> {
        Some(match name {
            "sentence_words" => self.sentence_words,
            "hard_words" => self.hard_words,
            "paragraph_sentences" => self.paragraph_sentences,
            "paragraph_words" => self.paragraph_words,
            "body_sentences" => self.body_sentences,
            "grade" => self.grade,
            _ => return None,
        })
    }
}

impl LimitSettings {
    /// The setting called `name`; `None` in it means the starting value.
    pub fn get_mut(&mut self, name: &str) -> Option<&mut Option<u32>> {
        Some(match name {
            "sentence_words" => &mut self.sentence_words,
            "hard_words" => &mut self.hard_words,
            "paragraph_sentences" => &mut self.paragraph_sentences,
            "paragraph_words" => &mut self.paragraph_words,
            "body_sentences" => &mut self.body_sentences,
            "grade" => &mut self.grade,
            _ => return None,
        })
    }

    fn over(&self, d: Limits) -> Limits {
        Limits {
            sentence_words: self.sentence_words.unwrap_or(d.sentence_words),
            hard_words: self.hard_words.unwrap_or(d.hard_words),
            paragraph_sentences: self.paragraph_sentences.unwrap_or(d.paragraph_sentences),
            paragraph_words: self.paragraph_words.unwrap_or(d.paragraph_words),
            body_sentences: self.body_sentences.unwrap_or(d.body_sentences),
            grade: self.grade.unwrap_or(d.grade),
        }
    }

    /// `section`: how the messages name these settings.
    pub fn validate(&self, section: &str) -> Result<()> {
        for (key, value, min, max) in [
            ("sentence_words", self.sentence_words, 5, 100),
            ("hard_words", self.hard_words, 5, 200),
            ("paragraph_sentences", self.paragraph_sentences, 0, 50),
            ("body_sentences", self.body_sentences, 0, 200),
            ("grade", self.grade, 1, 20),
        ] {
            if value.is_some_and(|v| v < min || v > max) {
                return Err(CoreError::Config(format!(
                    "{section}.{key}: expected a number from {min} to {max}"
                )));
            }
        }
        if self
            .paragraph_words
            .is_some_and(|v| v != 0 && !(20..=2000).contains(&v))
        {
            return Err(CoreError::Config(format!(
                "{section}.paragraph_words: expected 0 (no limit) or a number from 20 to 2000"
            )));
        }
        Ok(())
    }
}

/// `[write]`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WriteSettings {
    pub profile: ProfileChoice,
    pub audience: Audience,
    /// Categories that are not reported.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub off: Vec<Category>,
    pub email: LimitSettings,
    pub document: LimitSettings,
}

impl WriteSettings {
    pub fn validate(&self) -> Result<()> {
        self.email.validate("write.email")?;
        self.document.validate("write.document")
    }

    pub fn limits(&self, profile: Profile) -> Limits {
        match profile {
            Profile::Email => self.email.over(Limits::EMAIL),
            Profile::Document => self.document.over(Limits::DOCUMENT),
        }
    }

    /// The profile of a check: named, from the intent, `write.profile`, else by the text
    /// (contracts/cli.md `--profile`).
    pub fn profile_for(
        &self,
        named: Option<Profile>,
        intent: Option<Intent>,
        text: &str,
    ) -> Profile {
        named
            .or(intent.map(Intent::profile))
            .unwrap_or(match self.profile {
                ProfileChoice::Email => Profile::Email,
                ProfileChoice::Document => Profile::Document,
                ProfileChoice::Auto if text::has_subject(text) => Profile::Email,
                ProfileChoice::Auto => Profile::Document,
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_order() {
        let mut s = WriteSettings::default();
        let mail = "Subject: Hi\n\nText.";
        assert_eq!(s.profile_for(None, None, mail), Profile::Email);
        assert_eq!(s.profile_for(None, None, "Text."), Profile::Document);
        s.profile = ProfileChoice::Document;
        assert_eq!(s.profile_for(None, None, mail), Profile::Document);
        assert_eq!(
            s.profile_for(None, Some(Intent::Request), "Text."),
            Profile::Email
        );
        assert_eq!(
            s.profile_for(Some(Profile::Document), Some(Intent::Request), mail),
            Profile::Document
        );
    }
}
