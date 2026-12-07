//! Supported languages and script-based query language detection (research.md R4).

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    Zh,
    En,
    Ru,
}

impl Lang {
    pub const ALL: [Lang; 3] = [Lang::Zh, Lang::En, Lang::Ru];

    pub fn as_str(self) -> &'static str {
        match self {
            Lang::Zh => "zh",
            Lang::En => "en",
            Lang::Ru => "ru",
        }
    }
}

impl fmt::Display for Lang {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Lang {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "zh" => Ok(Lang::Zh),
            "en" => Ok(Lang::En),
            "ru" => Ok(Lang::Ru),
            other => Err(format!(
                "unsupported language '{other}' (expected zh, en or ru)"
            )),
        }
    }
}

/// What the script of a query tells us about its language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptGuess {
    /// Unambiguous: Han characters → Chinese, Cyrillic → Russian.
    Lang(Lang),
    /// Latin script only: English word or pinyin.
    Latin,
    /// Han and Cyrillic mixed: search everywhere as-is.
    Mixed,
    /// No letters at all (digits, punctuation, empty).
    Unknown,
}

impl ScriptGuess {
    /// Language to report as `detected_lang`, if any.
    pub fn lang(self) -> Option<Lang> {
        match self {
            ScriptGuess::Lang(l) => Some(l),
            ScriptGuess::Latin => Some(Lang::En),
            ScriptGuess::Mixed | ScriptGuess::Unknown => None,
        }
    }
}

pub fn is_han(c: char) -> bool {
    matches!(c as u32,
        0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x323AF | 0x3007)
}

pub fn is_cyrillic(c: char) -> bool {
    matches!(c as u32, 0x0400..=0x052F | 0x1C80..=0x1C8F | 0x2DE0..=0x2DFF | 0xA640..=0xA69F)
}

fn is_latin(c: char) -> bool {
    c.is_ascii_alphabetic() || matches!(c as u32, 0x00C0..=0x024F | 0x1E00..=0x1EFF)
}

/// Guess the query language from the scripts it contains.
pub fn detect_script(text: &str) -> ScriptGuess {
    let (mut han, mut cyr, mut lat) = (false, false, false);
    for c in text.chars() {
        han |= is_han(c);
        cyr |= is_cyrillic(c);
        lat |= is_latin(c);
    }
    match (han, cyr, lat) {
        (true, true, _) => ScriptGuess::Mixed,
        (true, false, _) => ScriptGuess::Lang(Lang::Zh),
        (false, true, _) => ScriptGuess::Lang(Lang::Ru),
        (false, false, true) => ScriptGuess::Latin,
        (false, false, false) => ScriptGuess::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn han_is_chinese() {
        assert_eq!(detect_script("图书馆"), ScriptGuess::Lang(Lang::Zh));
        assert_eq!(detect_script("圖書館"), ScriptGuess::Lang(Lang::Zh));
        assert_eq!(detect_script("T恤"), ScriptGuess::Lang(Lang::Zh));
    }

    #[test]
    fn cyrillic_is_russian() {
        assert_eq!(detect_script("книгами"), ScriptGuess::Lang(Lang::Ru));
        assert_eq!(detect_script("ЁЛКА"), ScriptGuess::Lang(Lang::Ru));
        assert_eq!(detect_script("кни́га"), ScriptGuess::Lang(Lang::Ru));
    }

    #[test]
    fn latin_is_english_or_pinyin() {
        assert_eq!(detect_script("library"), ScriptGuess::Latin);
        assert_eq!(detect_script("tú shū guǎn"), ScriptGuess::Latin);
        assert_eq!(detect_script("tu2 shu1 guan3"), ScriptGuess::Latin);
        assert_eq!(ScriptGuess::Latin.lang(), Some(Lang::En));
    }

    #[test]
    fn mixed_and_empty() {
        assert_eq!(detect_script("книга 书"), ScriptGuess::Mixed);
        assert_eq!(detect_script(""), ScriptGuess::Unknown);
        assert_eq!(detect_script("123 !?"), ScriptGuess::Unknown);
        assert_eq!(ScriptGuess::Mixed.lang(), None);
    }

    #[test]
    fn parse_lang() {
        assert_eq!("ZH".parse::<Lang>(), Ok(Lang::Zh));
        assert!("de".parse::<Lang>().is_err());
    }
}
