//! Data of the writing assistant (specs/008-writing-assistant data-model.md §5): the
//! user's own words, and dismissed findings as keyed hashes. No text is stored: a mark
//! cannot be turned back into words, and the same finding has another mark on another
//! machine (research R6).

use std::collections::HashSet;

use rusqlite::{OptionalExtension, params};
use serde::Serialize;
use sha2::{Digest, Sha256};

use super::db::{UserDb, now_rfc3339};
use crate::write::Category;
use crate::{CoreError, Result};

/// Longest own word, in characters.
const MAX_WORD_CHARS: usize = 60;

type Mark = [u8; 32];

// ------------------------------------------------------------------ own words

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OwnWord {
    pub word: String,
    pub added_at: String,
}

/// Lowercase, with a straight apostrophe, as the spelling rule compares words.
fn normalize(word: &str) -> Result<String> {
    let w = word.trim().to_lowercase().replace('’', "'");
    let letters = w.chars().any(char::is_alphabetic);
    let fits = w
        .chars()
        .all(|c| c.is_alphanumeric() || matches!(c, '-' | '\''));
    if !letters || !fits || w.chars().count() > MAX_WORD_CHARS {
        return Err(CoreError::InvalidInput(format!(
            "'{}' is not one word",
            word.trim()
        )));
    }
    Ok(w)
}

/// Adds words that are never reported as unknown; returns how many are new. One bad word
/// adds nothing.
pub fn add_words(db: &UserDb, words: &[String]) -> Result<usize> {
    let words = words
        .iter()
        .map(|w| normalize(w))
        .collect::<Result<Vec<_>>>()?;
    let mut new = 0;
    for w in words {
        new += db.conn().execute(
            "INSERT OR IGNORE INTO write_words (word, added_at) VALUES (?1, ?2)",
            params![w, now_rfc3339()],
        )?;
    }
    Ok(new)
}

/// Removes words; [`CoreError::NotFound`] names the first one that is not in the list, and
/// then nothing is removed.
pub fn remove_words(db: &UserDb, words: &[String]) -> Result<()> {
    let known = own_words(db)?;
    let words: Vec<String> = words.iter().map(|w| w.trim().to_lowercase()).collect();
    if let Some(w) = words
        .iter()
        .find(|w| !known.iter().any(|k| k.word == w.replace('’', "'")))
    {
        return Err(CoreError::NotFound(format!("'{w}' is not in your words")));
    }
    for w in words {
        db.conn().execute(
            "DELETE FROM write_words WHERE word = ?1",
            params![w.replace('’', "'")],
        )?;
    }
    Ok(())
}

/// In alphabetical order.
pub fn own_words(db: &UserDb) -> Result<Vec<OwnWord>> {
    let mut stmt = db
        .conn()
        .prepare("SELECT word, added_at FROM write_words ORDER BY word")?;
    let rows = stmt.query_map([], |r| {
        Ok(OwnWord {
            word: r.get(0)?,
            added_at: r.get(1)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

// ------------------------------------------------------------------ dismissed findings

/// What makes a finding the same one in a later check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    pub category: Category,
    pub rule: String,
    /// The sentence around the place; empty for findings about the whole text.
    pub sentence: String,
    /// The marked words, or the beginning of the text.
    pub words: String,
}

impl Identity {
    /// Every field with its length, so that no two findings give the same bytes.
    fn mark(&self, key: &[u8]) -> Mark {
        let line = |s: &str| {
            s.split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase()
        };
        let mut h = Sha256::new();
        h.update(key);
        for field in [
            self.category.as_str().to_owned(),
            self.rule.clone(),
            line(&self.sentence),
            line(&self.words),
        ] {
            h.update((field.len() as u64).to_le_bytes());
            h.update(field.as_bytes());
        }
        h.finalize().into()
    }
}

/// The dismissed findings of this machine, loaded for one check.
#[derive(Debug, Default)]
pub struct Marks {
    /// `None` before the first dismissal.
    key: Option<Vec<u8>>,
    marks: HashSet<Mark>,
}

impl Marks {
    pub fn load(db: &UserDb) -> Result<Self> {
        let mut stmt = db.conn().prepare("SELECT mark FROM write_dismissed")?;
        let marks = stmt
            .query_map([], |r| r.get::<_, Mark>(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(Self {
            key: key(db)?,
            marks,
        })
    }

    pub fn contains(&self, id: &Identity) -> bool {
        self.key
            .as_ref()
            .is_some_and(|k| !self.marks.is_empty() && self.marks.contains(&id.mark(k)))
    }
}

fn key(db: &UserDb) -> Result<Option<Vec<u8>>> {
    Ok(db
        .conn()
        .query_row("SELECT key FROM write_key WHERE id = 1", [], |r| r.get(0))
        .optional()?)
}

pub fn dismiss(db: &UserDb, id: &Identity) -> Result<()> {
    db.conn().execute(
        "INSERT OR IGNORE INTO write_key (id, key) VALUES (1, randomblob(32))",
        [],
    )?;
    let key = key(db)?.expect("made above");
    db.conn().execute(
        "INSERT OR IGNORE INTO write_dismissed (mark, added_at) VALUES (?1, ?2)",
        params![id.mark(&key), now_rfc3339()],
    )?;
    Ok(())
}

/// Shows a finding again; `false` when it was not dismissed.
pub fn restore(db: &UserDb, id: &Identity) -> Result<bool> {
    let Some(key) = key(db)? else {
        return Ok(false);
    };
    let n = db.conn().execute(
        "DELETE FROM write_dismissed WHERE mark = ?1",
        params![id.mark(&key)],
    )?;
    Ok(n > 0)
}

pub fn count_dismissed(db: &UserDb) -> Result<usize> {
    let n: u32 = db
        .conn()
        .query_row("SELECT COUNT(*) FROM write_dismissed", [], |r| r.get(0))?;
    Ok(n as usize)
}

/// Removes all marks; returns how many there were.
pub fn clear_dismissed(db: &UserDb) -> Result<usize> {
    Ok(db.conn().execute("DELETE FROM write_dismissed", [])?)
}
