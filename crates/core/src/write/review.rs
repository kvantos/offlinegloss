//! Going through the findings of one text (research R6, R9): dismissed findings are hidden,
//! decisions change a working copy, and the file is written only when the owner says so.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use super::text::{CharMap, Document, Shape, Span};
use super::{CheckRequest, CheckResult, Finding, Origin, ParagraphBreak, Place, by_category};
use crate::structure::breaks::blank_line;
use crate::userdata::write_marks::{Identity, Marks};
use crate::{CoreError, Result};

/// Testing hook: piped input counts as a terminal. `test-util` builds only.
pub const ENV_TEST_TERMINAL: &str = "OFFLINEGLOSS_TEST_TERMINAL";

pub fn assume_terminal() -> bool {
    cfg!(feature = "test-util") && std::env::var_os(ENV_TEST_TERMINAL).is_some()
}

// ------------------------------------------------------------------ dismissed findings

/// Characters at the beginning of the text that identify findings about the whole text.
const WHOLE_TEXT_CHARS: usize = 200;

/// The sentences of one text, to tell its findings apart.
pub struct Sentences<'a> {
    text: &'a str,
    spans: Vec<Span>,
    map: CharMap,
}

impl<'a> Sentences<'a> {
    /// `shape` as in [`Document::parse`].
    pub fn new(text: &'a str, shape: impl Into<Shape>) -> Self {
        let doc = Document::parse(text, shape);
        Self {
            text,
            spans: doc.sentences().map(|(_, s)| s.span.clone()).collect(),
            map: CharMap::new(text),
        }
    }

    /// The sentence where `place` begins; outside of sentences, its line.
    pub fn around(&self, place: &Place) -> Place {
        let at = self.map.byte_at(place.start);
        let end = self.map.byte_at(place.end);
        let s = match self.spans.iter().find(|s| s.contains(&at)) {
            Some(s) => s.start..s.end.max(end),
            None => {
                let start = self.text[..at].rfind('\n').map_or(0, |i| i + 1);
                let stop = self.text[end..]
                    .find('\n')
                    .map_or(self.text.len(), |i| end + i);
                start..stop
            }
        };
        Place {
            start: self.map.char_at(s.start),
            end: self.map.char_at(s.end),
            quote: self.text[s].to_owned(),
        }
    }

    /// What identifies `f` at `place`; `None`: the whole text.
    pub fn identity(&self, f: &Finding, place: Option<&Place>) -> Identity {
        let (sentence, words) = match place {
            Some(p) => (self.around(p).quote, p.quote.clone()),
            None => (
                String::new(),
                self.text.chars().take(WHOLE_TEXT_CHARS).collect(),
            ),
        };
        Identity {
            category: f.category,
            rule: f.rule.clone(),
            sentence,
            words,
        }
    }
}

/// Leaves out dismissed findings, or marks them `hidden` with `show`. Of a finding with
/// several places only the dismissed ones go. Returns how many findings are dismissed.
pub fn hide(
    text: &str,
    shape: impl Into<Shape>,
    findings: &mut Vec<Finding>,
    marks: &Marks,
    show: bool,
) -> usize {
    let sentences = Sentences::new(text, shape);
    let mut n = 0;
    findings.retain_mut(|f| {
        let dismissed = |p: Option<&Place>| marks.contains(&sentences.identity(f, p));
        let keep: Vec<bool> = f.places.iter().map(|p| !dismissed(Some(p))).collect();
        let all = if f.places.is_empty() {
            dismissed(None)
        } else {
            !keep.contains(&true)
        };
        if all {
            n += 1;
            f.hidden = true;
            return show;
        }
        if !show {
            let mut keep = keep.into_iter();
            f.places.retain(|_| keep.next() == Some(true));
        }
        true
    });
    n
}

impl CheckResult {
    /// [`hide`] for the findings so far, with the count in the summary.
    pub fn hide_dismissed(&mut self, req: &CheckRequest, marks: &Marks, show: bool) {
        let shape = req.shape(self.profile == super::Profile::Email);
        let n = hide(&req.text, shape, &mut self.findings, marks, show);
        self.summary.hidden = Some(n);
        self.summary.by_category = by_category(&self.findings);
    }
}

// ------------------------------------------------------------------ working copy

/// One change of the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub before: String,
    pub after: String,
    /// The first words of the paragraph that begins here, when a blank line was put in.
    pub paragraph: Option<String>,
}

/// A finding that was dismissed or skipped; it is not asked about again in this review.
#[derive(Debug, Clone, PartialEq)]
struct Decided {
    finding: Finding,
    dismissed: bool,
}

/// The working copy and the findings still open, each with one place at most.
#[derive(Debug, Clone, PartialEq)]
pub struct Review {
    text: String,
    open: Vec<Finding>,
    decided: Vec<Decided>,
    changes: Vec<Change>,
}

/// One finding per place: every place is its own decision.
fn per_place(findings: Vec<Finding>) -> impl Iterator<Item = Finding> {
    findings.into_iter().flat_map(|f| {
        let places = match f.places.len() {
            0 => vec![Vec::new()],
            _ => f.places.iter().map(|p| vec![p.clone()]).collect(),
        };
        places.into_iter().map(move |places| Finding {
            places,
            ..f.clone()
        })
    })
}

fn same(a: &Finding, b: &Finding) -> bool {
    let at = |f: &Finding| f.places.first().map(|p| (p.start, p.end));
    (a.category, &a.rule, at(a)) == (b.category, &b.rule, at(b))
}

/// `text` without the characters `start..end`, and with `new` there.
fn replaced(text: &str, start: usize, end: usize, new: &str) -> String {
    let map = CharMap::new(text);
    let (a, b) = (map.byte_at(start), map.byte_at(end));
    format!("{}{new}{}", &text[..a], &text[b..])
}

impl Review {
    pub fn new(text: String, findings: Vec<Finding>) -> Self {
        let mut r = Self {
            text,
            open: per_place(findings).collect(),
            decided: Vec::new(),
            changes: Vec::new(),
        };
        r.sort();
        r
    }

    /// By place, the longer one first; the whole text last.
    fn sort(&mut self) {
        self.open.sort_by_key(|f| match f.places.first() {
            Some(p) => (false, p.start, std::cmp::Reverse(p.end)),
            None => (true, 0, std::cmp::Reverse(0)),
        });
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn changes(&self) -> &[Change] {
        &self.changes
    }

    /// How many findings are open.
    pub fn left(&self) -> usize {
        self.open.len()
    }

    pub fn current(&self) -> Option<&Finding> {
        self.open.first()
    }

    /// The current finding stays as it is.
    pub fn skip(&mut self) {
        self.decide(false);
    }

    /// Like [`Review::skip`]; the owner stores the mark.
    pub fn dismiss(&mut self) {
        self.decide(true);
    }

    fn decide(&mut self, dismissed: bool) {
        if !self.open.is_empty() {
            let finding = self.open.remove(0);
            self.decided.push(Decided { finding, dismissed });
        }
    }

    /// Dismissed findings with their places in the text as it is now. Their sentences may
    /// have changed since, so their marks are stored once more when the text is saved.
    pub fn dismissed(&self) -> impl Iterator<Item = &Finding> {
        self.decided
            .iter()
            .filter(|d| d.dismissed)
            .map(|d| &d.finding)
    }

    /// Replaces the characters `start..end`; everything else stays byte for byte. An empty
    /// `new` also takes one of the two spaces that would be left. The rules run again
    /// afterwards: see [`Review::refresh`].
    pub fn replace(&mut self, start: usize, end: usize, new: &str) {
        let map = CharMap::new(&self.text);
        let span = map.byte_at(start)..map.byte_at(end);
        let before = self.text[span.clone()].to_owned();
        let (mut start, mut end) = (start, end);
        if new.is_empty() {
            let space_before = self.text[..span.start].ends_with(' ');
            let after = self.text[span.end..].chars().next();
            if space_before && after.is_none_or(|c| c.is_whitespace() || ".,;:!?)".contains(c)) {
                start -= 1;
            } else if after == Some(' ') {
                end += 1;
            }
        }
        if before == new {
            return;
        }
        self.text = replaced(&self.text, start, end, new);
        self.changes.push(Change {
            before,
            after: new.to_owned(),
            paragraph: None,
        });

        let len = new.chars().count();
        let chars: Vec<char> = self.text.chars().collect();
        // Moves a place behind the change; `None` when the change touches it.
        let shift = |p: &Place| {
            if p.end <= start {
                return Some(p.clone());
            }
            (p.start >= end).then(|| Place {
                start: p.start + len - (end - start),
                end: p.end + len - (end - start),
                quote: p.quote.clone(),
            })
        };
        self.open.retain_mut(|f| {
            let Some(p) = f.places.first_mut() else {
                return true;
            };
            // Advice on words that are no longer there would undo the change.
            shift(p).map(|s| *p = s).is_some()
        });
        self.decided.retain_mut(|d| {
            let Some(p) = d.finding.places.first_mut() else {
                return true;
            };
            if let Some(s) = shift(p) {
                *p = s;
                return true;
            }
            // A skipped sentence stays skipped when one of its words changes.
            if p.start <= start && p.end >= end && (p.start, p.end) != (start, end) {
                p.end = p.end + len - (end - start);
                p.quote = chars[p.start..p.end].iter().collect();
                return p.start < p.end;
            }
            false
        });
    }

    /// Puts a blank line before the sentence of `b`; only the white space there changes (011
    /// FR-018). The rules run again afterwards, as after [`Review::replace`].
    pub fn break_at(&mut self, b: &ParagraphBreak) {
        let map = CharMap::new(&self.text);
        let at = map.byte_at(b.at);
        let start = map.char_at(self.text[..at].trim_end().len());
        let known = self.changes.len();
        self.replace(start, b.at, blank_line(&self.text));
        if let Some(c) = self.changes.get_mut(known) {
            c.paragraph = Some(b.quote.clone());
        }
    }

    /// Takes the rule findings of the changed text. Findings already decided do not come
    /// back; findings of the model stay as they are.
    pub fn refresh(&mut self, rules: Vec<Finding>) {
        self.open.retain(|f| f.origin == Origin::Model);
        let decided = &self.decided;
        self.open
            .extend(per_place(rules).filter(|f| !decided.iter().any(|d| same(&d.finding, f))));
        self.sort();
    }
}

// ------------------------------------------------------------------ the file

/// A text file as it was read.
#[derive(Debug, Clone)]
pub struct Source {
    path: PathBuf,
    hash: [u8; 32],
    /// A byte order mark at the start is kept, but it is not part of the text.
    bom: bool,
}

fn hash(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

impl Source {
    /// The file and its text.
    pub fn read(path: &Path) -> Result<(Self, String)> {
        let bytes = fs::read(path).map_err(|e| CoreError::io(path, e))?;
        let hash = hash(&bytes);
        let text = String::from_utf8(bytes).map_err(|_| {
            CoreError::InvalidInput(format!("{} is not UTF-8 text", path.display()))
        })?;
        let without = text.strip_prefix('\u{feff}');
        let source = Self {
            path: path.to_owned(),
            hash,
            bom: without.is_some(),
        };
        Ok((source, without.unwrap_or(&text).to_owned()))
    }

    /// Whether `path` is the file that was read.
    pub fn is(&self, path: &Path) -> bool {
        match (fs::canonicalize(path), fs::canonicalize(&self.path)) {
            (Ok(a), Ok(b)) => a == b,
            _ => path == self.path,
        }
    }

    /// Writes `text` to `target`, through a temporary file next to it. The file that was
    /// read is only replaced when it is still the same.
    pub fn save(&self, target: &Path, text: &str) -> Result<()> {
        if self.is(target) {
            let now = fs::read(&self.path).map(|b| hash(&b)).ok();
            if now != Some(self.hash) {
                return Err(CoreError::invalid_data(
                    &self.path,
                    "the file has changed since it was read, so it was not overwritten; save to \
                     another file with --out",
                ));
            }
        }
        // A link stays a link: the file behind it is replaced.
        let target = fs::canonicalize(target).unwrap_or_else(|_| target.to_owned());
        let name = target.file_name().unwrap_or_default().to_string_lossy();
        let tmp = target.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
        let bom = if self.bom { "\u{feff}" } else { "" };
        let write = || {
            // Not readable by more people than the file itself.
            let mut f = fs::File::create_new(&tmp)?;
            if let Ok(m) = fs::metadata(&target).or_else(|_| fs::metadata(&self.path)) {
                f.set_permissions(m.permissions())?;
            }
            f.write_all(bom.as_bytes())?;
            f.write_all(text.as_bytes())?;
            f.sync_all()?;
            fs::rename(&tmp, &target)
        };
        write().map_err(|e: std::io::Error| {
            if e.kind() != std::io::ErrorKind::AlreadyExists {
                let _ = fs::remove_file(&tmp);
            }
            CoreError::io(&target, e)
        })
    }
}
