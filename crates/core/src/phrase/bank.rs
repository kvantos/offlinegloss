//! The built-in phrase bank (009 research R6): phrases grouped by what they do, each with
//! meaning, register and an example. Written from the design inputs §7 and general usage;
//! the maintainer's private notes are never copied (FR-023).

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use super::{FunctionRef, Group, Kind, PhraseItem, Register, Source, find_words};

/// A phrase bank function (data-model.md §4 Function).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Function {
    pub id: String,
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    pub phrases: Vec<BankPhrase>,
}

/// One phrase (data-model.md §4 BankPhrase).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BankPhrase {
    pub text: String,
    pub meaning: String,
    pub register: Register,
    pub example: String,
    /// `request` only: politeness from 1 (direct) to 4 (most polite).
    #[serde(default)]
    pub level: Option<u8>,
}

#[derive(Deserialize)]
struct BankFile {
    functions: Vec<Function>,
}

/// Every function, in the order of `en/bank.json`.
pub fn all() -> &'static [Function] {
    static BANK: OnceLock<Vec<Function>> = OnceLock::new();
    BANK.get_or_init(|| {
        let f: BankFile = serde_json::from_str(include_str!("en/bank.json"))
            .expect("en/bank.json is valid (tested)");
        f.functions
    })
}

/// A function in `phrase --functions` and `GET /v1/phrase/functions`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FunctionInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    pub phrases: usize,
}

pub fn functions() -> Vec<FunctionInfo> {
    all()
        .iter()
        .map(|f| FunctionInfo {
            id: f.id.clone(),
            name: f.name.clone(),
            description: f.description.clone(),
            phrases: f.phrases.len(),
        })
        .collect()
}

/// How a query found a function.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    /// The query is the function's id.
    Id,
    /// The query is one of its other names.
    Alias,
    /// A phrase of the function contains the query.
    Phrase,
    /// The query is close to its id or a name (a typo).
    Close,
}

fn norm(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
        .replace('-', " ")
}

/// Edit distance (insertions, deletions, substitutions) between two short strings.
pub fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut cur = vec![i + 1; b.len() + 1];
        for (j, cb) in b.iter().enumerate() {
            let sub = prev[j] + usize::from(ca != cb);
            cur[j + 1] = sub.min(prev[j + 1] + 1).min(cur[j] + 1);
        }
        prev = cur;
    }
    prev[b.len()]
}

/// Functions for `query` (research R6): its id or another name; else functions with a
/// phrase that contains the query as whole words; else, for queries of 5 or more
/// characters, the function with an id or name of 5 or more characters that is close: a
/// longer or shorter form of it, or at most 1 edit away (2 from 8 characters). Short names
/// are not compared, since 2 edits would be half of one ("least" is not "please").
pub fn find(query: &str) -> Vec<(&'static Function, How)> {
    let q = norm(query);
    if q.is_empty() {
        return Vec::new();
    }
    for f in all() {
        if norm(&f.id) == q {
            return vec![(f, How::Id)];
        }
        if f.aliases.iter().any(|a| norm(a) == q) {
            return vec![(f, How::Alias)];
        }
    }
    if q.chars().count() >= 3 {
        let by_phrase: Vec<_> = all()
            .iter()
            .filter(|f| {
                f.phrases
                    .iter()
                    .any(|p| find_words(&p.text.replace('…', " "), &q).is_some())
            })
            .map(|f| (f, How::Phrase))
            .collect();
        if !by_phrase.is_empty() {
            return by_phrase;
        }
    }
    if q.chars().count() >= 5 {
        let q = q.as_str();
        let best = all()
            .iter()
            .flat_map(|f| {
                std::iter::once(&f.id)
                    .chain(&f.aliases)
                    .map(|n| norm(n))
                    .filter(|n| n.chars().count() >= 5)
                    .filter_map(move |n| {
                        // A longer or shorter form of the name ("contrasting") is close too.
                        if q.starts_with(&n) || n.starts_with(q) {
                            return Some((f, 1));
                        }
                        let allowed = if n.chars().count() >= 8 { 2 } else { 1 };
                        let d = edit_distance(&n, q);
                        (d <= allowed).then_some((f, d))
                    })
            })
            .min_by_key(|(_, d)| *d);
        if let Some((f, _)) = best {
            return vec![(f, How::Close)];
        }
    }
    Vec::new()
}

/// The group of one function.
pub fn group(f: &Function) -> Group {
    Group {
        kind: Kind::Bank,
        pos: None,
        meaning: Some(f.description.clone()),
        example: None,
        function: Some(FunctionRef {
            id: f.id.clone(),
            name: f.name.clone(),
        }),
        results: f
            .phrases
            .iter()
            .map(|p| PhraseItem {
                meaning: Some(p.meaning.clone()),
                example: Some(p.example.clone()),
                level: p.level,
                ..PhraseItem::new(p.text.clone(), p.register, Source::PhraseBank)
            })
            .collect(),
    }
}

/// Bank groups for a query.
pub fn search(query: &str) -> Vec<Group> {
    find(query).into_iter().map(|(f, _)| group(f)).collect()
}

#[cfg(test)]
mod tests {
    use super::edit_distance;

    #[test]
    fn distances() {
        assert_eq!(edit_distance("contrast", "contrasting"), 3);
        assert_eq!(edit_distance("apology", "apologgy"), 1);
        assert_eq!(edit_distance("", "abc"), 3);
        assert_eq!(edit_distance("thanks", "thanks"), 0);
    }
}
