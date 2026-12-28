//! Places where a new paragraph could start (specs/011-text-structure R5, data-model §6), found
//! by changes in the words, without a model. They are proposals; for a check, a block without
//! paragraphs is read as if they were accepted.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use super::format::{self, Format, Role};
use super::lang::{Function, Language, TopicUnit};
use super::paragraphs::Paragraph;
use super::{Block, BlockKind, Reading, Span};

/// Aim in a solid block: one paragraph for this many sentences.
pub const SPLIT_SENTENCES: usize = 5;
/// Sentences compared on each side of a possible break.
pub const BREAK_WINDOW: usize = 4;
/// Fewest sentences of a new paragraph.
pub const MIN_SIDE: usize = 2;
/// A block with more sentences than this, and more than [`SOLID_WORDS`], is solid.
pub const SOLID_SENTENCES: usize = 10;
pub const SOLID_WORDS: usize = 200;
/// Characters that count as one word where words are not divided by spaces.
pub const CHARS_PER_WORD: f32 = 1.75;

/// Topic words named on each side of a break.
const TOPIC_WORDS: usize = 3;
/// Letters that are left of a word when its ending is taken off.
const STEM_LETTERS: usize = 4;
/// Longest repeated piece shown for a language without spaces.
const LONGEST_PIECE: usize = 4;
/// Words, or characters, of [`Break::quote`].
const QUOTE_WORDS: usize = 6;
const QUOTE_CHARS: usize = 12;

/// How long a paragraph may be; 0 = no limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limit {
    pub sentences: usize,
    pub words: usize,
}

impl Limit {
    pub const EMAIL: Limit = Limit {
        sentences: 5,
        words: 0,
    };
    pub const OTHER: Limit = Limit {
        sentences: 0,
        words: 200,
    };

    pub fn is_passed(self, size: Size) -> bool {
        self.sentences > 0 && size.sentences > self.sentences
            || self.words > 0 && size.words > self.words as f32
    }

    /// Paragraphs that a paragraph of `size` needs.
    fn parts(self, size: Size) -> usize {
        let of = |n: f32, limit: usize| match limit {
            0 => 1,
            _ => (n / limit as f32).ceil() as usize,
        };
        of(size.sentences as f32, self.sentences).max(of(size.words, self.words))
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Size {
    pub sentences: usize,
    /// Where words are not divided by spaces: characters, [`CHARS_PER_WORD`] for a word.
    pub words: f32,
}

impl Size {
    fn is_solid(self) -> bool {
        self.sentences > SOLID_SENTENCES && self.words > SOLID_WORDS as f32
    }
}

/// The length of `text` in words.
pub fn words(text: &str, lang: &Language) -> f32 {
    if lang.space_between_sentences {
        text.split_whitespace()
            .filter(|w| w.contains(char::is_alphanumeric))
            .count() as f32
    } else {
        text.chars().filter(|c| lang.script.has(*c)).count() as f32 / CHARS_PER_WORD
    }
}

/// A place where a new paragraph could start.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Break {
    /// `b1`… in text order.
    pub id: String,
    /// The paragraph it divides; among assumed paragraphs, the one that ends here.
    pub paragraph: usize,
    /// Start of the sentence that would begin the paragraph, in characters.
    pub at: usize,
    /// The first words of that sentence.
    pub quote: String,
    /// Topic words that are frequent only before or only after it.
    pub before: Vec<String>,
    pub after: Vec<String>,
    pub reason: String,
}

// ------------------------------------------------------------------ topic words

/// A word as it is compared, and as it stands in the text.
struct Topic<'a> {
    key: String,
    shown: &'a str,
}

/// The topic words of `s`. To compare parts, every word counts that is not very common;
/// `named` leaves out those that say nothing in a reason.
fn topics<'a>(s: &'a str, lang: &Language, named: bool) -> Vec<Topic<'a>> {
    if lang.topic_unit == TopicUnit::Pairs {
        return pieces(s, lang, 2, named)
            .map(|p| Topic {
                key: p.to_owned(),
                shown: p,
            })
            .collect();
    }
    s.split(|c: char| !c.is_alphabetic())
        .filter_map(|w| {
            let lower = w.to_lowercase();
            let words = &lang.words;
            let empty =
                words.common_words.contains(&lower) || named && words.empty_words.contains(&lower);
            if empty || lower.chars().count() < 3 {
                return None;
            }
            let key = match &lang.topic_unit {
                TopicUnit::Endings(all) => all
                    .iter()
                    .filter_map(|e| lower.strip_suffix(e.as_str()))
                    .find(|rest| rest.chars().count() >= STEM_LETTERS)
                    .unwrap_or(&lower)
                    .to_owned(),
                TopicUnit::Prefix(n) => lower.chars().take(*n).collect(),
                TopicUnit::Pairs => lower,
            };
            Some(Topic { key, shown: w })
        })
        .collect()
}

/// Every `n` neighbouring characters of the script; `named`: without those that say nothing.
fn pieces<'a>(s: &'a str, lang: &Language, n: usize, named: bool) -> impl Iterator<Item = &'a str> {
    let empty: HashSet<char> = lang
        .words
        .empty_words
        .iter()
        .filter(|_| named)
        .filter_map(|w| w.chars().next())
        .collect();
    let chars: Vec<(usize, char)> = s.char_indices().collect();
    let script = lang.script;
    (0..(chars.len() + 1).saturating_sub(n)).filter_map(move |i| {
        let all = &chars[i..i + n];
        let last = all[n - 1];
        all.iter()
            .all(|(_, c)| script.has(*c) && !empty.contains(c))
            .then(|| &s[all[0].0..last.0 + last.1.len_utf8()])
    })
}

/// How much the words change at every sentence, compared with the places around it.
fn changes(keys: &[HashMap<&str, usize>]) -> Vec<f32> {
    let n = keys.len();
    let mut found_in: HashMap<&str, usize> = HashMap::new();
    for w in keys.iter().flat_map(HashMap::keys) {
        *found_in.entry(w).or_default() += 1;
    }
    let weight = |w: &str| (1.0 + n as f32 / found_in[w] as f32).ln();
    // Sums run in the order of the words, so that the result is always the same.
    let side = |r: Span| {
        let mut sum: BTreeMap<&str, f32> = BTreeMap::new();
        for (w, c) in keys[r].iter().flatten() {
            *sum.entry(w).or_default() += *c as f32;
        }
        for (w, c) in &mut sum {
            *c *= weight(w);
        }
        sum
    };
    let length = |s: &BTreeMap<&str, f32>| s.values().map(|v| v * v).sum::<f32>().sqrt();
    let mut same = vec![1.0; n];
    for (g, same) in same.iter_mut().enumerate().skip(1) {
        let a = side(g.saturating_sub(BREAK_WINDOW)..g);
        let b = side(g..(g + BREAK_WINDOW).min(n));
        let shared: f32 = a.iter().filter_map(|(w, v)| Some(v * b.get(w)?)).sum();
        let lengths = length(&a) * length(&b);
        *same = if lengths > 0.0 { shared / lengths } else { 0.0 };
    }
    let most = |r: Span| same[r].iter().copied().fold(0.0, f32::max);
    let near = BREAK_WINDOW - 1;
    (0..n)
        .map(|g| match g {
            0 => 0.0,
            _ => {
                most(g.saturating_sub(near).max(1)..g + 1) + most(g..(g + near + 1).min(n))
                    - 2.0 * same[g]
            }
        })
        .collect()
}

// ------------------------------------------------------------------ places

/// Characters of a line that tell what it is.
const LINE_START: usize = 200;

/// Whether a line that begins at `at` is still text, and not a list item or a heading: "1. The".
fn can_start(text: &str, at: usize, format: Format) -> bool {
    // Its beginning tells; the rest of a text can be one line.
    let rest = &text[at..];
    let end = rest
        .char_indices()
        .nth(LINE_START)
        .map_or(rest.len(), |(i, _)| i);
    let line = rest[..end].lines().next().unwrap_or("");
    format::lines(line, format)
        .first()
        .is_some_and(|l| l.role == Role::Text && !l.starts)
}

/// The sentences of a block that have words.
fn sentences<'a>(text: &str, b: &'a Block) -> Vec<&'a Span> {
    b.sentences
        .iter()
        .filter(|s| text[(*s).clone()].contains(char::is_alphanumeric))
        .collect()
}

/// The sentences of a paragraph that would begin a new one; none when it is neither solid nor
/// over `limit`. What comes out is not divided again when the breaks are in the text. The
/// second value tells how much the words change there.
fn places(
    text: &str,
    sentences: &[&Span],
    lang: &Language,
    format: Format,
    limit: Limit,
) -> Vec<(usize, f32)> {
    let n = sentences.len();
    if !lang.can(Function::Breaks) || n < 2 * MIN_SIDE {
        return Vec::new();
    }
    let long: Vec<f32> = sentences
        .iter()
        .map(|s| words(&text[(*s).clone()], lang))
        .collect();
    let size = |part: Span| Size {
        sentences: part.len(),
        words: long[part].iter().sum(),
    };
    let too_long = |s: Size| s.is_solid() || limit.is_passed(s);
    let whole = size(0..n);
    if !too_long(whole) {
        return Vec::new();
    }
    let solid = if whole.is_solid() {
        n.div_ceil(SPLIT_SENTENCES)
    } else {
        1
    };
    let want = solid.max(limit.parts(whole)).max(2) - 1;

    let topics: Vec<Vec<Topic>> = sentences
        .iter()
        .map(|s| topics(&text[(*s).clone()], lang, false))
        .collect();
    let keys: Vec<HashMap<&str, usize>> = topics
        .iter()
        .map(|all| {
            let mut count = HashMap::new();
            for t in all {
                *count.entry(t.key.as_str()).or_default() += 1;
            }
            count
        })
        .collect();
    let change = changes(&keys);
    let mut best: Vec<usize> = (MIN_SIDE..=n - MIN_SIDE)
        .filter(|&g| can_start(text, sentences[g].start, format))
        // The end of a text that stops inside a sentence would be read as a heading. Only a
        // few words can be one, so the sentences before the last ones need no look.
        .filter(|&g| {
            n - g > super::HEADING_WORDS
                || !super::reads_as_heading(&text[sentences[g].start..sentences[n - 1].end], format)
        })
        .collect();
    // Where the words tell nothing, parts of the same size are the best guess.
    let uneven = |g: usize| {
        let part = n as f32 / (want + 1) as f32;
        let parts = g as f32 / part;
        (parts - parts.round()).abs() * part
    };
    best.sort_by(|&a, &b| {
        change[b]
            .total_cmp(&change[a])
            .then(uneven(a).total_cmp(&uneven(b)))
    });

    let mut out: Vec<usize> = Vec::new();
    let mut taken = vec![false; n];
    for &g in &best {
        if out.len() < want && !taken[g + 1 - MIN_SIDE..(g + MIN_SIDE).min(n)].contains(&true) {
            taken[g] = true;
            out.push(g);
        }
    }
    out.sort_unstable();
    // The place of each sentence among the best.
    let mut rank = vec![usize::MAX; n];
    for (i, &g) in best.iter().enumerate() {
        rank[g] = i;
    }
    // A part that is still too long gets its own best break.
    let mut from = 0;
    let mut i = 0;
    while i <= out.len() {
        let to = out.get(i).copied().unwrap_or(n);
        let next = (from + MIN_SIDE..(to + 1).saturating_sub(MIN_SIDE))
            .filter(|&g| rank[g] != usize::MAX)
            .min_by_key(|&g| rank[g])
            .filter(|_| too_long(size(from..to)));
        if let Some(g) = next {
            out.insert(i, g);
        } else {
            from = to;
            i += 1;
        }
    }
    out.into_iter().map(|g| (g, change[g])).collect()
}

/// The sentences that begin the assumed paragraphs of a solid block.
pub(super) fn starts(text: &str, b: &Block, lang: Option<&Language>, r: &Reading) -> Vec<Span> {
    let Some(lang) = lang.filter(|_| is_solid(text, b, lang)) else {
        return Vec::new();
    };
    let sentences = sentences(text, b);
    places(text, &sentences, lang, r.format, r.limit)
        .into_iter()
        .map(|(g, _)| sentences[g].clone())
        .collect()
}

/// Whether a block has no paragraphs although it is long enough for some.
pub(super) fn is_solid(text: &str, b: &Block, lang: Option<&Language>) -> bool {
    let Some(lang) = lang.filter(|_| b.kind == BlockKind::Paragraph) else {
        return false;
    };
    let sentences = sentences(text, b);
    Size {
        sentences: sentences.len(),
        words: sentences
            .iter()
            .map(|s| words(&text[(*s).clone()], lang))
            .sum(),
    }
    .is_solid()
}

// ------------------------------------------------------------------ proposals

/// A break while its text is at hand.
#[derive(Debug, Clone)]
pub struct Proposal {
    /// Start of the sentence, in bytes.
    pub at: usize,
    /// How much the words change there; to choose the best ones of a paragraph.
    pub change: f32,
    pub quote: String,
    pub before: Vec<String>,
    pub after: Vec<String>,
    pub reason: String,
}

/// The proposals for one block: the borders of its assumed paragraphs, and what `limit` asks
/// for. The limit may be the user's own; the assumed paragraphs do not depend on it, so that
/// their numbers are the same for everyone.
pub fn of_block(text: &str, b: &Block, r: &Reading, limit: Limit) -> Vec<Proposal> {
    let lang = r.languages.of_paragraph(&text[b.span.clone()], r.whole);
    let Some(lang) = lang.filter(|_| b.kind == BlockKind::Paragraph) else {
        return Vec::new();
    };
    let sentences = sentences(text, b);
    let mut found = if is_solid(text, b, Some(lang)) {
        places(text, &sentences, lang, r.format, r.limit)
    } else {
        Vec::new()
    };
    let borders: Vec<usize> = [0]
        .into_iter()
        .chain(found.iter().map(|f| f.0))
        .chain([sentences.len()])
        .collect();
    for w in borders.windows(2) {
        let more = places(text, &sentences[w[0]..w[1]], lang, r.format, limit);
        found.extend(more.into_iter().map(|(g, change)| (g + w[0], change)));
    }
    found.sort_by_key(|f| f.0);
    let start = |i: usize| sentences[found[i].0].start;
    (0..found.len())
        .map(|i| {
            let (g, change) = found[i];
            let at = start(i);
            let from = if i == 0 { b.span.start } else { start(i - 1) };
            let to = if i + 1 < found.len() {
                start(i + 1)
            } else {
                b.span.end
            };
            let (before, after) = turn(&text[from..at], &text[at..to], lang);
            Proposal {
                at,
                change,
                quote: quote(&text[sentences[g].clone()], lang),
                reason: reason(&before, &after),
                before,
                after,
            }
        })
        .collect()
}

/// The proposals for every solid or overlong paragraph among `blocks`, whose numbers are in
/// `paragraphs`.
pub fn propose(
    text: &str,
    blocks: &[Block],
    paragraphs: &[Paragraph],
    r: &Reading,
    limit: Limit,
) -> Vec<Break> {
    let mut out = Vec::new();
    // Characters up to a byte, counted once.
    let (mut chars, mut upto) = (0, 0);
    for p in blocks.iter().flat_map(|b| of_block(text, b, r, limit)) {
        chars += text[upto..p.at].chars().count();
        upto = p.at;
        out.push(Break {
            id: format!("b{}", out.len() + 1),
            paragraph: paragraphs.partition_point(|x| x.span.start < p.at),
            at: chars,
            quote: p.quote,
            before: p.before,
            after: p.after,
            reason: p.reason,
        });
    }
    out
}

fn quote(s: &str, lang: &Language) -> String {
    let line = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let out: String = if lang.space_between_sentences {
        let words: Vec<_> = line.split(' ').take(QUOTE_WORDS).collect();
        words.join(" ")
    } else {
        line.chars().take(QUOTE_CHARS).collect()
    };
    let more = out.len() < line.len();
    out + if more { " …" } else { "" }
}

fn reason(before: &[String], after: &[String]) -> String {
    let (b, a) = (before.join(", "), after.join(", "));
    match (before.is_empty(), after.is_empty()) {
        (false, false) => format!("The text turns from “{b}” to “{a}”."),
        (true, false) => format!("Here the text turns to “{a}”."),
        (false, true) => format!("Up to here the text is about “{b}”."),
        (true, true) => "The sentences before and after it share few words.".into(),
    }
}

/// The topic words of the parts before and after a break that the other part does not have.
fn turn(before: &str, after: &str, lang: &Language) -> (Vec<String>, Vec<String>) {
    let (b, a) = (counted(before, lang), counted(after, lang));
    (
        frequent(&b, after, &a, lang),
        frequent(&a, before, &b, lang),
    )
}

/// A topic word: how often it is there, and how it is shown.
struct Counted<'a> {
    key: String,
    times: usize,
    forms: Vec<&'a str>,
}

/// The topic words in the order of their first places.
fn counted<'a>(s: &'a str, lang: &Language) -> Vec<Counted<'a>> {
    let all: Vec<Topic> = if lang.topic_unit == TopicUnit::Pairs {
        // Longer pieces are easier to read than pairs.
        (2..=LONGEST_PIECE)
            .flat_map(|n| pieces(s, lang, n, true))
            .map(|p| Topic {
                key: p.to_owned(),
                shown: p,
            })
            .collect()
    } else {
        topics(s, lang, true)
    };
    let mut out: Vec<Counted> = Vec::new();
    let mut place: HashMap<String, usize> = HashMap::new();
    for t in all {
        let i = *place.entry(t.key.clone()).or_insert(out.len());
        if i == out.len() {
            out.push(Counted {
                key: t.key,
                times: 0,
                forms: Vec::new(),
            });
        }
        out[i].times += 1;
        out[i].forms.push(t.shown);
    }
    out
}

/// Whether two topic words look like forms of one word, which their keys do not show: "чай" and
/// "чая", "needle" and "needles".
fn alike(a: &str, b: &str) -> bool {
    let (la, lb) = (a.chars().count(), b.chars().count());
    let shared = a.chars().zip(b.chars()).take_while(|(x, y)| x == y).count();
    la.abs_diff(lb) <= 2 && shared + 1 >= la.min(lb)
}

/// The most frequent words of a part that are not in the other one.
fn frequent(own: &[Counted], other: &str, theirs: &[Counted], lang: &Language) -> Vec<String> {
    let pairs = lang.topic_unit == TopicUnit::Pairs;
    let there = |key: &str| {
        if pairs {
            other.contains(key)
        } else {
            theirs.iter().any(|t| alike(&t.key, key))
        }
    };
    // The longest of the pieces that are equally frequent comes first.
    let mut all: Vec<&Counted> = own.iter().filter(|t| t.times > 1).collect();
    all.sort_by_key(|t| {
        (
            std::cmp::Reverse(t.times),
            std::cmp::Reverse(pieces_len(t, lang)),
        )
    });
    let mut out: Vec<&Counted> = Vec::new();
    for t in all {
        let said = |o: &&Counted| {
            if pairs {
                o.key.chars().any(|c| t.key.contains(c))
            } else {
                alike(&o.key, &t.key)
            }
        };
        if out.len() < TOPIC_WORDS && !out.iter().any(said) && !there(&t.key) {
            out.push(t);
        }
    }
    out.into_iter().map(|t| shown(&t.forms)).collect()
}

fn pieces_len(t: &Counted, lang: &Language) -> usize {
    match lang.topic_unit {
        TopicUnit::Pairs => t.key.chars().count(),
        _ => 0,
    }
}

/// The most frequent form, the first one of several; a capital letter only where every form
/// has one.
fn shown(forms: &[&str]) -> String {
    let small = |w: &str| w.chars().next().is_some_and(char::is_lowercase);
    let some_small = forms.iter().any(|w| small(w));
    let times = |w: &str| forms.iter().filter(|x| **x == w).count();
    let mut best: Option<(&str, usize)> = None;
    for w in forms.iter().filter(|w| !some_small || small(w)) {
        let n = times(w);
        if best.is_none_or(|(_, most)| n > most) {
            best = Some((w, n));
        }
    }
    best.map_or_else(String::new, |(w, _)| w.to_owned())
}

/// A blank line as the text ends its lines.
pub fn blank_line(text: &str) -> &'static str {
    if text.contains("\r\n") {
        "\r\n\r\n"
    } else {
        "\n\n"
    }
}

/// The text with a blank line at each of these places (characters); nothing else is changed.
pub fn accept(text: &str, at: &[usize]) -> String {
    let mut at = at.to_vec();
    at.sort_unstable();
    at.dedup();
    let blank = blank_line(text);
    let mut out = String::with_capacity(text.len() + at.len() * blank.len());
    let mut next = at.into_iter().peekable();
    for (n, c) in text.chars().enumerate() {
        if next.next_if_eq(&n).is_some() {
            out.truncate(out.trim_end().len());
            if !out.is_empty() {
                out.push_str(blank);
            }
        }
        out.push(c);
    }
    out
}
