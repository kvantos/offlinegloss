//! What dividing, repairing and breaking a text need to know about its language: one
//! [`Language`] value each (specs/011-text-structure data-model §2). The functions get a list
//! of them, so a language is added by its own file and one line in [`Languages::builtin`].

mod en;
mod ru;
mod zh;

use std::collections::HashSet;
use std::sync::OnceLock;

use serde::Deserialize;

use super::format::{self, Format, Role};
use crate::lang::{is_cyrillic, is_han};
use crate::{CoreError, Result};

/// Share of common words from which a text is in a language that asks for one (R7).
pub const KNOWN_SHARE: f32 = 0.2;
/// Below this many words the script decides: a heading has too few common words.
const MIN_WORDS: usize = 5;
/// Letters of another language per letter of the script, from which they are no accident.
const OTHER_LETTERS: f32 = 0.005;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Script {
    Latin,
    Cyrillic,
    Han,
}

impl Script {
    const ALL: [Script; 3] = [Script::Han, Script::Cyrillic, Script::Latin];

    pub(super) fn has(self, c: char) -> bool {
        match self {
            Script::Han => is_han(c),
            Script::Cyrillic => is_cyrillic(c),
            Script::Latin => {
                c.is_ascii_alphabetic() || matches!(c as u32, 0x00C0..=0x024F | 0x1E00..=0x1EFF)
            }
        }
    }

    /// One Han character says about as much as three letters.
    fn weight(self) -> usize {
        if self == Script::Han { 3 } else { 1 }
    }

    /// The script with the most letters in `text`.
    pub fn of(text: &str) -> Option<Script> {
        let mut n = [0; 3];
        for c in text.chars() {
            if let Some(i) = Script::ALL.iter().position(|s| s.has(c)) {
                n[i] += Script::ALL[i].weight();
            }
        }
        // On a tie the first one counts.
        let most = *n.iter().max()?;
        (most > 0).then(|| Script::ALL[n.iter().position(|x| *x == most).unwrap_or(0)])
    }
}

/// The words of a line in any language; where they are not divided by spaces, two characters
/// count as one.
pub(super) fn rough_words(s: &str) -> usize {
    s.split_whitespace()
        .map(|w| w.chars().filter(|c| Script::Han.has(*c)).count())
        .map(|han| han.div_ceil(2).max(1))
        .sum()
}

/// What this feature can do in a language; a missing one is named to the user (FR-024).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Function {
    Sentences,
    Repair,
    Breaks,
    LongParagraph,
}

impl Function {
    pub const ALL: [Function; 4] = [
        Function::Sentences,
        Function::Repair,
        Function::Breaks,
        Function::LongParagraph,
    ];

    /// The name for people.
    pub fn label(self) -> &'static str {
        match self {
            Function::Sentences => "sentences",
            Function::Repair => "repair",
            Function::Breaks => "paragraph breaks",
            Function::LongParagraph => "too long paragraphs",
        }
    }
}

/// What counts as the same topic when passages are compared.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TopicUnit {
    /// Words without one of these endings.
    Endings(Vec<String>),
    /// The first letters of longer words.
    Prefix(usize),
    /// Every two neighbouring characters.
    Pairs,
}

/// The word lists of a language, from its `.json` file. All in lower case, besides
/// `caption_words`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Words {
    /// Very common words: they tell the language, and say nothing about the topic.
    pub common_words: HashSet<String>,
    /// Say nothing about the topic either, but do not tell the language. Where words are not
    /// divided by spaces: single characters.
    #[serde(default)]
    pub empty_words: HashSet<String>,
    /// Never end a sentence.
    pub abbreviations: HashSet<String>,
    /// End a sentence when a capital letter follows.
    pub abbreviations_mid: HashSet<String>,
    /// After a single capital letter and a period these begin a sentence: "building B. The".
    pub after_initial: HashSet<String>,
    /// Beginnings and endings that keep their hyphen at the end of a line.
    pub hyphen_starts: HashSet<String>,
    pub hyphen_ends: HashSet<String>,
    /// A beginning and the end of the second half that keep their hyphen together:
    /// "по-русски".
    #[serde(default)]
    pub hyphen_pairs: Vec<(String, String)>,
    /// Begin a caption: `Fig.`
    pub caption_words: Vec<String>,
}

impl Words {
    fn from_json(name: &str, data: &str) -> Self {
        serde_json::from_str(data).unwrap_or_else(|e| panic!("built-in {name}: {e}"))
    }
}

#[derive(Debug, Clone)]
pub struct Language {
    pub code: &'static str,
    pub name: &'static str,
    pub script: Script,
    /// Letters of the same script that this language does not have.
    pub other_letters: &'static str,
    /// Smallest share of common words; `None`: the script decides.
    pub common_share: Option<f32>,
    /// End a sentence when white space follows.
    pub end_marks: &'static str,
    /// End a sentence whatever follows, because nothing stands between sentences.
    pub tight_end_marks: &'static str,
    /// Whether lines and sentences are joined with a space.
    pub space_between_sentences: bool,
    pub space_between_lines: bool,
    /// A line this long was wrapped at a margin; shorter ones end on purpose (addresses).
    pub wrapped_line: usize,
    /// Single capital letters that are words, not initials.
    pub not_initials: &'static str,
    /// After a period, a lower case letter goes on with the sentence.
    pub lower_goes_on: bool,
    /// After direct speech, a dash and a lower case letter go on with the sentence.
    pub speech_dash: bool,
    pub words: Words,
    pub topic_unit: TopicUnit,
    pub supports: &'static [Function],
}

impl Language {
    pub fn can(&self, f: Function) -> bool {
        self.supports.contains(&f)
    }

    /// Refuses a function this language has no rules for, naming what is missing.
    pub fn require(&self, f: Function) -> Result<()> {
        if self.can(f) {
            return Ok(());
        }
        let missing: Vec<_> = Function::ALL
            .into_iter()
            .filter(|f| !self.can(*f))
            .map(Function::label)
            .collect();
        Err(CoreError::InvalidInput(format!(
            "not available for texts in {}: {}",
            self.name,
            missing.join(", ")
        )))
    }

    /// Share of common words among `words`.
    fn share(&self, words: &[String]) -> f32 {
        let common = words
            .iter()
            .filter(|w| self.words.common_words.contains(*w))
            .count();
        common as f32 / words.len().max(1) as f32
    }

    /// Whether too many letters belong to another language with the same script.
    fn ruled_out(&self, text: &str) -> bool {
        if self.other_letters.is_empty() {
            return false;
        }
        let (mut own, mut other) = (0, 0);
        for c in text.chars().filter(|c| self.script.has(*c)) {
            own += 1;
            other += usize::from(c.to_lowercase().any(|c| self.other_letters.contains(c)));
        }
        other as f32 > own as f32 * OTHER_LETTERS
    }
}

/// The languages a function knows.
#[derive(Debug, Clone)]
pub struct Languages(Vec<Language>);

impl Languages {
    /// The languages of this program.
    pub fn builtin() -> &'static Languages {
        static ALL: OnceLock<Languages> = OnceLock::new();
        ALL.get_or_init(|| Languages(vec![en::language(), ru::language(), zh::language()]))
    }

    pub fn new(all: Vec<Language>) -> Self {
        Self(all)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Language> {
        self.0.iter()
    }

    pub fn get(&self, code: &str) -> Option<&Language> {
        self.0.iter().find(|l| l.code == code)
    }

    /// The language of `text` by its words (FR-023); `None` when it is not one of these, or
    /// when there are no letters.
    pub fn recognise(&self, text: &str) -> Option<&Language> {
        let script = Script::of(text)?;
        let words: Vec<String> = text
            .split(|c: char| !c.is_alphabetic())
            .filter(|w| !w.is_empty())
            .map(str::to_lowercase)
            .collect();
        let mut best: Option<(&Language, f32)> = None;
        for l in self.0.iter().filter(|l| l.script == script) {
            if l.ruled_out(text) {
                continue;
            }
            let share = l.share(&words);
            let enough = words.len() < MIN_WORDS || l.common_share.is_none_or(|min| share >= min);
            if enough && best.is_none_or(|(_, s)| share > s) {
                best = Some((l, share));
            }
        }
        best.map(|(l, _)| l)
    }

    /// The language of a whole file. Code and tables count only while the text around them is
    /// recognised with them: their words belong to no language.
    pub fn recognise_file(&self, text: &str, format: Format) -> Option<&Language> {
        self.recognise(text).or_else(|| {
            let mut prose = String::new();
            for l in format::lines(text, format) {
                if l.role != Role::Fixed {
                    // Every second piece stands between two marks of code.
                    prose.extend(l.text(text).split('`').step_by(2));
                    prose.push('\n');
                }
            }
            self.recognise(&prose)
        })
    }

    /// The language of a paragraph in a text in `whole`: a list of names has no common words
    /// and takes the language of the text around it.
    pub fn of_paragraph<'a>(
        &'a self,
        paragraph: &str,
        whole: Option<&'a Language>,
    ) -> Option<&'a Language> {
        // A few words of another language with the same script say nothing.
        let script = Script::of(paragraph);
        let same = whole.filter(|w| script.is_none_or(|s| s == w.script));
        let few = paragraph
            .split(|c: char| !c.is_alphabetic())
            .filter(|w| !w.is_empty())
            .count()
            < MIN_WORDS;
        match self.recognise(paragraph) {
            Some(_) if few && same.is_some() => same,
            Some(l) => Some(l),
            None => same.filter(|w| !w.ruled_out(paragraph)),
        }
    }

    /// `A, B and C`, for messages.
    pub fn names(&self) -> String {
        let names: Vec<_> = self.0.iter().map(|l| l.name).collect();
        match names.as_slice() {
            [] => String::new(),
            [one] => (*one).to_owned(),
            [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
        }
    }

    /// The error for a text in a language that is not one of these.
    pub fn not_supported(&self) -> CoreError {
        CoreError::InvalidInput(format!(
            "this text seems to be in a language that is not supported; supported are {}",
            self.names()
        ))
    }
}
