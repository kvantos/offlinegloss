//! The text as blocks, sentences and words with byte positions (research R2). Built once
//! per check; every rule works on it.

use std::ops::Range;

use super::en;

pub type Span = Range<usize>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockKind {
    /// First line `Subject: …`; the span is what follows the colon.
    Subject,
    Greeting,
    Closing,
    Signature,
    Paragraph,
    Heading,
    ListItem,
    /// `>` lines; not checked and not counted.
    Quoted,
    /// Code fences and tables; not checked and not counted.
    Code,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WordKind {
    Word,
    /// Has digits: figures, dates, `Q3`.
    Number,
    /// Link, address, path or inline code; not checked and not counted.
    Opaque,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Word {
    pub span: Span,
    pub kind: WordKind,
    /// Lowercase with straight apostrophes, for matching.
    pub lower: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sentence {
    pub span: Span,
    pub words: Vec<Word>,
}

impl Sentence {
    /// Words that count toward the length.
    pub fn len(&self) -> usize {
        self.words
            .iter()
            .filter(|w| w.kind != WordKind::Opaque)
            .count()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Flesch–Kincaid grade of this sentence.
    pub fn grade(&self) -> f32 {
        grade(1, self.len(), self.syllables())
    }

    fn syllables(&self) -> usize {
        self.words
            .iter()
            .filter(|w| w.kind != WordKind::Opaque)
            .map(|w| syllables(&w.lower))
            .sum()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub kind: BlockKind,
    pub span: Span,
    /// Empty for blocks that are only looked at as a whole.
    pub sentences: Vec<Sentence>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stats {
    pub sentences: usize,
    pub words: usize,
    pub grade: f32,
    pub reading_secs: u32,
}

#[derive(Debug, Clone)]
pub struct Document<'a> {
    pub text: &'a str,
    pub blocks: Vec<Block>,
}

/// A heading and what stands under it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    pub heading: Span,
    /// Up to the next heading.
    pub body: Span,
}

/// A part of the whole text for people: number, heading and place (010 data-model §2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NumberedSection {
    pub number: usize,
    /// The heading's words; empty for section 0.
    pub heading: Span,
    /// From the start of the heading line to the next section.
    pub span: Span,
}

/// Whether the first line is `Subject: …`.
pub fn has_subject(text: &str) -> bool {
    text.trim_start()
        .get(..8)
        .is_some_and(|s| s.eq_ignore_ascii_case("subject:"))
}

/// One line without its line break, trimmed.
#[derive(Debug, Clone)]
struct Line {
    span: Span,
    /// Columns before the first character.
    indent: usize,
}

impl Line {
    fn s<'a>(&self, text: &'a str) -> &'a str {
        &text[self.span.clone()]
    }
}

fn trim(text: &str, span: Span) -> Span {
    let s = &text[span.clone()];
    let start = span.start + (s.len() - s.trim_start().len());
    let end = span.end - (s.len() - s.trim_end().len());
    start.min(end)..end
}

fn lines(text: &str) -> Vec<Line> {
    let mut out = Vec::new();
    let mut at = 0;
    for l in text.split_inclusive('\n') {
        let span = trim(text, at..at + l.len());
        out.push(Line {
            indent: span.start - at,
            span,
        });
        at += l.len();
    }
    out
}

/// Length of a list marker with the space after it: `- `, `* `, `• `, `1. `, `b) `.
fn list_marker(s: &str) -> Option<usize> {
    let marker = s.split(char::is_whitespace).next()?;
    let rest = &s[marker.len()..];
    let body = rest.trim_start();
    if body.is_empty() {
        return None;
    }
    let numbered = || {
        let n = marker.strip_suffix(['.', ')'])?;
        let digits = !n.is_empty() && n.len() <= 3 && n.bytes().all(|b| b.is_ascii_digit());
        let letter = marker.ends_with(')') && n.len() == 1 && n.as_bytes()[0].is_ascii_lowercase();
        (digits || letter).then_some(())
    };
    (matches!(marker, "-" | "*" | "+" | "•" | "–" | "—") || numbered().is_some())
        .then(|| s.len() - body.len())
}

fn ends_sentence(s: &str) -> bool {
    s.trim_end_matches(['"', '\'', '”', '’', ')', ']', '*', '_'])
        .ends_with(['.', '!', '?', '…', ':', ';'])
}

impl<'a> Document<'a> {
    /// `email`: look for a greeting, a closing and a signature.
    pub fn parse(text: &'a str, email: bool) -> Self {
        let lines = lines(text);
        let mut blocks: Vec<Block> = Vec::new();
        let mut i = 0;
        while i < lines.len() && lines[i].span.is_empty() {
            i += 1;
        }
        if has_subject(text) {
            let l = &lines[i];
            let span = trim(text, l.span.start + 8..l.span.end);
            blocks.push(Block {
                kind: BlockKind::Subject,
                span,
                sentences: Vec::new(),
            });
            i += 1;
        }
        let first_body = blocks.len();

        // Groups of lines up to a blank line; markers start a block of their own.
        while i < lines.len() {
            let s = lines[i].s(text);
            if s.is_empty() {
                i += 1;
            } else if let Some(fence) = ["```", "~~~"].into_iter().find(|f| s.starts_with(f)) {
                let start = i;
                i += 1;
                while i < lines.len() && !lines[i].s(text).starts_with(fence) {
                    i += 1;
                }
                let last = i.min(lines.len() - 1);
                blocks.push(plain(BlockKind::Code, &lines[start..=last]));
                i += 1;
            } else if s.starts_with('>') || s.starts_with('|') {
                let (mark, kind) = if s.starts_with('>') {
                    ('>', BlockKind::Quoted)
                } else {
                    ('|', BlockKind::Code)
                };
                let start = i;
                while i < lines.len() && lines[i].s(text).starts_with(mark) {
                    i += 1;
                }
                blocks.push(plain(kind, &lines[start..i]));
            } else if s.starts_with('#') && s.trim_start_matches('#').starts_with([' ', '\t']) {
                let hashes = s.len() - s.trim_start_matches('#').len();
                let span = trim(text, lines[i].span.start + hashes..lines[i].span.end);
                blocks.push(prose(text, BlockKind::Heading, vec![span]));
                i += 1;
            } else if let Some(marker) = list_marker(s) {
                let first = lines[i].span.start + marker..lines[i].span.end;
                let mut spans = vec![first];
                i += 1;
                // Lines that go on with the item.
                while i < lines.len() && continues(text, &lines[i]) && lines[i].indent > 0 {
                    spans.push(lines[i].span.clone());
                    i += 1;
                }
                blocks.push(prose(text, BlockKind::ListItem, spans));
            } else {
                let start = i;
                while i < lines.len() && continues(text, &lines[i]) {
                    i += 1;
                }
                let mut group = &lines[start..i];
                let first = blocks.len() == first_body;
                if email && first && is_greeting(group[0].s(text)) {
                    blocks.push(plain(BlockKind::Greeting, &group[..1]));
                    group = &group[1..];
                }
                if group.is_empty() {
                    continue;
                }
                let rest_is_empty = lines[i..].iter().all(|l| l.span.is_empty());
                let single = group.len() == 1 && !ends_sentence(group[0].s(text));
                let short = group[0].s(text).split_whitespace().count() <= 12;
                if single && short && !email && !(first && rest_is_empty) {
                    blocks.push(prose(text, BlockKind::Heading, vec![group[0].span.clone()]));
                } else {
                    blocks.push(prose(text, BlockKind::Paragraph, join_wrapped(text, group)));
                }
            }
        }
        let mut doc = Self { text, blocks };
        if email {
            doc.find_closing(&lines);
        }
        doc
    }

    /// Splits off a closing such as `Best regards,` and what follows it.
    fn find_closing(&mut self, lines: &[Line]) {
        let text = self.text;
        let body: Vec<&Line> = lines
            .iter()
            .filter(|l| !l.span.is_empty())
            .filter(|l| {
                self.blocks.iter().any(|b| {
                    matches!(b.kind, BlockKind::Paragraph | BlockKind::Heading)
                        && b.span.start <= l.span.start
                        && l.span.end <= b.span.end
                })
            })
            .collect();
        // A signature has a few short lines, so the closing is near the end.
        let closing = body
            .iter()
            .rev()
            .take(8)
            .find(|l| is_closing(l.s(text)))
            .map(|l| l.span.clone());
        if let Some(c) = closing {
            self.cut_from(c.start);
            self.blocks.push(Block {
                kind: BlockKind::Closing,
                span: c.clone(),
                sentences: Vec::new(),
            });
            let rest: Vec<Line> = lines
                .iter()
                .filter(|l| l.span.start >= c.end && !l.span.is_empty())
                .cloned()
                .collect();
            // Quoted replies below the signature are skipped like everywhere.
            let own = rest
                .iter()
                .position(|l| l.s(text).starts_with('>'))
                .unwrap_or(rest.len());
            if own > 0 {
                self.blocks.push(plain(BlockKind::Signature, &rest[..own]));
            }
            if own < rest.len() {
                self.blocks.push(plain(BlockKind::Quoted, &rest[own..]));
            }
            return;
        }
        // No closing: a last block such as `Ivan` is still a signature.
        let paragraphs = self
            .blocks
            .iter()
            .filter(|b| b.kind == BlockKind::Paragraph)
            .count();
        if let Some(b) = self.blocks.last_mut()
            && b.kind == BlockKind::Paragraph
            && paragraphs > 1
            && text[b.span.clone()]
                .lines()
                .all(|l| l.split_whitespace().count() <= 4 && !ends_sentence(l.trim()))
        {
            b.kind = BlockKind::Signature;
            b.sentences.clear();
        }
    }

    /// Drops everything from `at` on; a paragraph that goes over `at` is shortened.
    fn cut_from(&mut self, at: usize) {
        self.blocks.retain(|b| b.span.start < at);
        if let Some(b) = self.blocks.last_mut()
            && b.span.end > at
        {
            b.sentences.retain(|s| s.span.end <= at);
            b.span = trim(self.text, b.span.start..at);
        }
    }

    /// The sections under the title. The title's own text introduces the others, so it is
    /// not one of them.
    pub fn sections(&self) -> Vec<Section> {
        let headings: Vec<&Block> = self
            .blocks
            .iter()
            .filter(|b| b.kind == BlockKind::Heading)
            .collect();
        // Number of `#`; 0 for a short line of its own.
        let level = |b: &Block| {
            let before = self.text[..b.span.start].trim_end_matches([' ', '\t']);
            before.len() - before.trim_end_matches('#').len()
        };
        let starts_with_heading =
            matches!(self.blocks.first(), Some(b) if b.kind == BlockKind::Heading);
        let title = match headings.as_slice() {
            [first, second, ..] if starts_with_heading => {
                level(first) == 0 || level(first) < level(second)
            }
            _ => false,
        };
        let ends = headings
            .iter()
            .skip(1)
            .map(|b| self.text[..b.span.start].rfind('\n').unwrap_or_default())
            .chain([self.text.len()]);
        headings
            .iter()
            .zip(ends)
            .skip(usize::from(title))
            .map(|(b, end)| Section {
                heading: b.span.clone(),
                body: b.span.end..end,
            })
            .collect()
    }

    /// Sentences of all checked blocks, with their block.
    pub fn sentences(&self) -> impl Iterator<Item = (&Block, &Sentence)> {
        self.blocks
            .iter()
            .flat_map(|b| b.sentences.iter().map(move |s| (b, s)))
    }

    /// Every heading starts a section, numbered from 1; the text before the first heading is
    /// section 0 when it has words. A heading directly followed by another one belongs to the
    /// next section. Together they cover the whole text (specs/010-long-texts data-model §2).
    pub fn numbered_sections(&self) -> Vec<NumberedSection> {
        let line_start = |at: usize| self.text[..at].rfind('\n').map_or(0, |i| i + 1);
        let headings: Vec<&Block> = self
            .blocks
            .iter()
            .filter(|b| b.kind == BlockKind::Heading)
            .collect();
        let mut out = Vec::new();
        let first = headings
            .first()
            .map_or(self.text.len(), |b| line_start(b.span.start));
        if self.text[..first].chars().any(char::is_alphanumeric) {
            out.push(NumberedSection {
                number: 0,
                heading: 0..0,
                span: 0..first,
            });
        }
        let mut start: Option<usize> = None;
        for (i, b) in headings.iter().enumerate() {
            let begin = *start.get_or_insert(line_start(b.span.start));
            let end = headings
                .get(i + 1)
                .map_or(self.text.len(), |n| line_start(n.span.start));
            if !self.text[b.span.end..end]
                .chars()
                .any(char::is_alphanumeric)
                && i + 1 < headings.len()
            {
                continue;
            }
            out.push(NumberedSection {
                number: out
                    .iter()
                    .filter(|s: &&NumberedSection| s.number > 0)
                    .count()
                    + 1,
                heading: b.span.clone(),
                span: begin..end,
            });
            start = None;
        }
        out
    }

    pub fn stats(&self) -> Stats {
        let (mut sentences, mut words, mut syll) = (0, 0, 0);
        for (_, s) in self.sentences().filter(|(_, s)| !s.is_empty()) {
            sentences += 1;
            words += s.len();
            syll += s.syllables();
        }
        Stats {
            sentences,
            words,
            grade: (grade(sentences, words, syll) * 10.0).round() / 10.0,
            // 200 words per minute, rounded up.
            reading_secs: (words * 3).div_ceil(10) as u32,
        }
    }
}

fn plain(kind: BlockKind, lines: &[Line]) -> Block {
    Block {
        kind,
        span: lines[0].span.start..lines[lines.len() - 1].span.end,
        sentences: Vec::new(),
    }
}

fn prose(text: &str, kind: BlockKind, pieces: Vec<Span>) -> Block {
    Block {
        kind,
        span: pieces[0].start..pieces[pieces.len() - 1].end,
        sentences: pieces
            .into_iter()
            .flat_map(|p| split_sentences(text, p))
            .collect(),
    }
}

/// Whether the line belongs to the paragraph or list item before it.
fn continues(text: &str, l: &Line) -> bool {
    let s = l.s(text);
    !(s.is_empty()
        || s.starts_with(['>', '|', '#'])
        || s.starts_with("```")
        || s.starts_with("~~~")
        || list_marker(s).is_some())
}

/// Joins lines that were wrapped at a margin; short lines stay pieces of their own, so an
/// address does not become one long sentence.
fn join_wrapped(text: &str, lines: &[Line]) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::new();
    let mut prev_len = 0;
    for l in lines {
        let s = l.s(text);
        let wrapped = prev_len >= 45 || s.starts_with(char::is_lowercase);
        match out.last_mut() {
            Some(p) if wrapped => p.end = l.span.end,
            _ => out.push(l.span.clone()),
        }
        prev_len = s.chars().count();
    }
    out
}

/// `Hi Anna,` `Dear colleagues,` `Mark,`
fn is_greeting(line: &str) -> bool {
    let n = line.split_whitespace().count();
    let lower = line.to_lowercase();
    let word = en::rules().greetings.iter().any(|g| {
        lower
            .strip_prefix(g.as_str())
            .is_some_and(|r| !r.starts_with(char::is_alphanumeric))
    });
    (word && n <= 7 && !line.ends_with(['.', '?']))
        || (n <= 3 && line.ends_with(',') && line.starts_with(char::is_uppercase))
}

/// `Best regards,` `Thanks a lot, they looked great!`
fn is_closing(line: &str) -> bool {
    let lower = line.to_lowercase();
    line.split_whitespace().count() <= 7
        && !line.ends_with(['.', '?', ':'])
        && en::rules().closings.iter().any(|c| {
            lower
                .strip_prefix(c.as_str())
                .is_some_and(|r| !r.starts_with(char::is_alphanumeric))
        })
}

/// Splits a piece of a block into sentences. A period after an abbreviation or an initial
/// does not end one; a lowercase word after a real end does not hide it.
fn split_sentences(text: &str, piece: Span) -> Vec<Sentence> {
    let s = &text[piece.clone()];
    let mut out = Vec::new();
    let mut start = 0;
    let mut code = false;
    let mut it = s.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        if c == '`' {
            code = !code;
        }
        if code || !matches!(c, '.' | '?' | '!' | '…') {
            continue;
        }
        let mut end = i + c.len_utf8();
        while let Some(&(j, n)) = it.peek() {
            if !matches!(n, '.' | '?' | '!' | '…') {
                break;
            }
            end = j + n.len_utf8();
            it.next();
        }
        let marks = end;
        while let Some(&(j, n)) = it.peek() {
            if !matches!(n, '"' | '\'' | '”' | '’' | '»' | ')' | ']' | '*' | '_') {
                break;
            }
            end = j + n.len_utf8();
            it.next();
        }
        let rest = &s[end..];
        if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
            continue;
        }
        let lower_next = rest.trim_start().starts_with(char::is_lowercase);
        let run = &s[i..marks];
        let go_on = if run == "." {
            end == marks && is_abbreviation(&s[start..i], rest.trim_start())
        } else {
            // "Really?" she asked. / Well… maybe.
            lower_next && (end > marks || run.contains("..") || run.contains('…'))
        };
        if !go_on {
            push_sentence(text, piece.start + start..piece.start + end, &mut out);
            start = end;
        }
    }
    push_sentence(text, piece.start + start..piece.end, &mut out);
    out
}

/// Whether the period after `before` belongs to an abbreviation.
fn is_abbreviation(before: &str, next: &str) -> bool {
    let word = before
        .rsplit(|c: char| c.is_whitespace() || matches!(c, '(' | '[' | '"' | '“'))
        .next()
        .unwrap_or("");
    let lower = word.to_lowercase();
    let lang = en::rules();
    if lang.abbreviations.contains(&lower) {
        return true;
    }
    // "etc." and "U.S." may also end a sentence: look at the next word.
    let dotted = lang.abbreviations_mid.contains(&lower)
        || (word.contains('.') && word.split('.').all(|p| p.chars().count() == 1));
    if dotted {
        return !next.starts_with(char::is_uppercase);
    }
    // Initials: "J. Smith", but "you and I. Then" and "building B. The room".
    let next_word: String = next.chars().take_while(|c| c.is_alphabetic()).collect();
    let mut ch = word.chars();
    matches!((ch.next(), ch.next()), (Some(c), None) if c.is_uppercase() && c != 'I'
        && next.starts_with(char::is_uppercase)
        && !lang.is_function_word(&next_word.to_lowercase()))
}

fn push_sentence(text: &str, span: Span, out: &mut Vec<Sentence>) {
    let span = trim(text, span);
    if span.is_empty() {
        return;
    }
    let words = words(text, span.clone());
    if !words.is_empty() {
        out.push(Sentence { span, words });
    }
}

fn is_apostrophe(c: char) -> bool {
    matches!(c, '\'' | '’')
}

/// Lowercase with straight apostrophes.
pub fn fold(s: &str) -> String {
    s.to_lowercase().replace('’', "'")
}

fn is_opaque(chunk: &str) -> bool {
    let c = chunk.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '>', '"', '\'', '”']);
    let dotted_name = || {
        // example.org, config.toml; not "e.g", "U.S" or "3.5".
        let parts: Vec<&str> = c.split('.').collect();
        parts.len() > 1
            && parts.iter().all(|p| !p.is_empty())
            && parts.iter().any(|p| p.chars().count() > 1)
            && c.chars().any(char::is_alphabetic)
            && parts.iter().all(|p| {
                p.chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '-' | '/' | '_'))
            })
    };
    c.contains("://")
        || c.contains('\\')
        || c.contains('_') && !c.trim_matches('_').is_empty() && c.trim_matches('_').contains('_')
        || c.strip_prefix(['/', '~']).is_some_and(|r| r.len() > 1)
        || c.starts_with("./")
        || c.starts_with("www.")
        || c.contains('@')
        || c.matches('/').count() > 1 && c.contains(char::is_alphabetic)
        || c.starts_with("--") && c.len() > 2 && !c[2..].starts_with('-')
        || dotted_name()
}

/// Words of a sentence; links, addresses, paths and inline code are one opaque word each.
fn words(text: &str, span: Span) -> Vec<Word> {
    let s = &text[span.clone()];
    let mut out = Vec::new();
    let mut push = |range: Span, kind: WordKind| {
        out.push(Word {
            lower: fold(&s[range.clone()]),
            span: span.start + range.start..span.start + range.end,
            kind,
        });
    };
    let mut at = 0;
    while at < s.len() {
        let rest = &s[at..];
        let c = rest.chars().next().expect("not at the end");
        // Inline code, and the address of a Markdown link.
        let closing = match c {
            '`' => Some('`'),
            '(' if s[..at].ends_with(']') => Some(')'),
            '<' if rest[1..].starts_with("http") => Some('>'),
            _ => None,
        };
        if let Some(q) = closing
            && let Some(n) = rest[1..].find(q)
        {
            push(at..at + n + 2, WordKind::Opaque);
            at += n + 2;
            continue;
        }
        let starts_chunk = s[..at]
            .chars()
            .next_back()
            .is_none_or(|p| p.is_whitespace() || matches!(p, '(' | '[' | '"' | '“' | '\'' | '<'));
        if starts_chunk && !c.is_whitespace() {
            let len = rest.find(char::is_whitespace).unwrap_or(rest.len());
            // A Markdown link is text and address, not one chunk.
            if !rest[..len].contains("](") && is_opaque(&rest[..len]) {
                let chunk = rest[..len].trim_end_matches([
                    '.', ',', ';', ':', '!', '?', ')', ']', '>', '"', '\'', '”',
                ]);
                push(at..at + chunk.len(), WordKind::Opaque);
                at += chunk.len();
                continue;
            }
        }
        if !c.is_alphanumeric() {
            at += c.len_utf8();
            continue;
        }
        let len = word_len(rest);
        let kind = if rest[..len].contains(|c: char| c.is_ascii_digit()) {
            WordKind::Number
        } else {
            WordKind::Word
        };
        push(at..at + len, kind);
        at += len;
    }
    out
}

/// Length of the word at the start of `s`: letters and digits with inner apostrophes and
/// hyphens, separators inside figures and dates, periods inside `e.g` and `U.S`.
fn word_len(s: &str) -> usize {
    let mut end = 0;
    let mut it = s.char_indices().peekable();
    let mut prev = ' ';
    while let Some((i, c)) = it.next() {
        let next = it.peek().map(|&(_, n)| n);
        let inner = match c {
            c if c.is_alphanumeric() => true,
            // Combining marks belong to the letter before them.
            '\u{300}'..='\u{36f}' => true,
            '-' => next.is_some_and(char::is_alphanumeric),
            c if is_apostrophe(c) => next.is_some_and(char::is_alphanumeric),
            '.' | ',' | ':' | '/' => {
                prev.is_ascii_digit() && next.is_some_and(|n| n.is_ascii_digit())
                    || c == '.' && prev.is_alphabetic() && next.is_some_and(char::is_alphabetic)
            }
            _ => false,
        };
        if !inner {
            break;
        }
        end = i + c.len_utf8();
        prev = c;
    }
    end
}

/// Syllables by vowel groups, with the usual corrections for a silent e.
pub fn syllables(word: &str) -> usize {
    let w: Vec<char> = word
        .chars()
        .filter(|c| c.is_alphabetic())
        .flat_map(char::to_lowercase)
        .collect();
    let vowel = |c: char| {
        matches!(
            c,
            'a' | 'e' | 'i' | 'o' | 'u' | 'y' | 'é' | 'è' | 'ö' | 'ü' | 'ä'
        )
    };
    let groups = w
        .iter()
        .enumerate()
        .filter(|&(i, &c)| vowel(c) && (i == 0 || !vowel(w[i - 1])))
        .count();
    let n = w.len();
    let ends = |s: &str| n > s.len() && w[n - s.len()..].iter().copied().eq(s.chars());
    let before = |back: usize| n > back && vowel(w[n - back - 1]);
    let silent = if ends("e") {
        // "make", but "table" and "the"
        !(before(1) || ends("le") && !before(2))
    } else if ends("ed") {
        // "moved", but "needed"
        !(before(2) || ends("ted") || ends("ded"))
    } else if ends("es") {
        // "makes", but "boxes"
        !(before(2)
            || ["ses", "zes", "xes", "ches", "shes", "ces", "ges"]
                .iter()
                .any(|e| ends(e))
            || ends("les") && n > 3 && !before(3))
    } else {
        false
    };
    groups.saturating_sub(usize::from(silent)).max(1)
}

/// Flesch–Kincaid grade, not below 0.
fn grade(sentences: usize, words: usize, syllables: usize) -> f32 {
    if sentences == 0 || words == 0 {
        return 0.0;
    }
    let (s, w, y) = (sentences as f32, words as f32, syllables as f32);
    (0.39 * w / s + 11.8 * y / w - 15.59).max(0.0)
}

/// Byte positions to character positions.
pub struct CharMap {
    /// Byte start of every character, then the length.
    starts: Vec<usize>,
}

impl CharMap {
    pub fn new(text: &str) -> Self {
        Self {
            starts: text
                .char_indices()
                .map(|(i, _)| i)
                .chain([text.len()])
                .collect(),
        }
    }

    pub fn char_at(&self, byte: usize) -> usize {
        self.starts.partition_point(|&b| b < byte)
    }

    /// Byte position of character `n` (the end of the text when there are fewer).
    pub fn byte_at(&self, n: usize) -> usize {
        self.starts[n.min(self.starts.len() - 1)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(text: &str, email: bool) -> Vec<(BlockKind, &str)> {
        Document::parse(text, email)
            .blocks
            .iter()
            .map(|b| (b.kind, &text[b.span.clone()]))
            .collect()
    }

    fn sents(text: &str) -> Vec<&str> {
        Document::parse(text, false)
            .sentences()
            .map(|(_, s)| &text[s.span.clone()])
            .collect()
    }

    fn tokens(text: &str) -> Vec<(&str, WordKind)> {
        Document::parse(text, false)
            .sentences()
            .flat_map(|(_, s)| s.words.clone())
            .map(|w| (&text[w.span], w.kind))
            .collect()
    }

    #[test]
    fn numbered_sections_cover_the_whole_text() {
        let of = |text: &str| -> Vec<(usize, String, String)> {
            let doc = Document::parse(text, false);
            let s = doc.numbered_sections();
            // No gaps, no overlap.
            assert_eq!(s.first().map(|x| x.span.start), Some(0));
            assert_eq!(s.last().map(|x| x.span.end), Some(text.len()));
            for w in s.windows(2) {
                assert_eq!(w[0].span.end, w[1].span.start);
            }
            s.iter()
                .map(|x| {
                    (
                        x.number,
                        text[x.heading.clone()].to_owned(),
                        text[x.span.clone()].trim().replace('\n', "|"),
                    )
                })
                .collect()
        };
        let t = "Some intro words.\n\n# Report\n\nGoal here.\n\n## Costs\n\n### Detail\n\nIt cost 5 euros.\n";
        assert_eq!(
            of(t),
            [
                (0, String::new(), "Some intro words.".into()),
                (1, "Report".into(), "# Report||Goal here.".into()),
                (
                    2,
                    "Detail".into(),
                    "## Costs||### Detail||It cost 5 euros.".into()
                ),
            ]
        );
        // Without words before the first heading there is no section 0.
        let t = "# Title\n\nText.\n\n## Two\n\nMore.";
        assert_eq!(of(t).iter().map(|s| s.0).collect::<Vec<_>>(), [1, 2]);
        // No heading at all: one section 0.
        assert_eq!(of("Just text.\n\nMore text.").len(), 1);
    }

    #[test]
    fn sections_leave_out_the_title() {
        let of = |text: &str| -> Vec<String> {
            let doc = Document::parse(text, false);
            let s = doc.sections();
            s.iter()
                .map(|s| {
                    let body = text[s.body.clone()].trim().replace('\n', " ");
                    format!("{}: {body}", &text[s.heading.clone()])
                })
                .collect()
        };
        let md = "# Title\n\nIntro.\n\n## One\n\nA b.\n\nC d.\n\n## Two\n\nE f.";
        assert_eq!(of(md), ["One: A b.  C d.", "Two: E f."]);
        // Headings of the same level: no title.
        assert_eq!(of("# One\n\nA b.\n\n# Two\n\nE f.").len(), 2);
        assert_eq!(
            of("Intro text.\n\n## One\n\nA b.\n\n### Two\n\nE f.").len(),
            2
        );
        let plain = "Title\n\nIntro.\n\nOne\n\nA b.\n\nTwo\n\nE f.";
        assert_eq!(of(plain), ["One: A b.", "Two: E f."]);
        assert!(of("Only text. No heading.").is_empty());
    }

    #[test]
    fn email_blocks() {
        use BlockKind::*;
        let t = "Subject: Figures\n\nHi Anna,\n\nPlease call me.\n\n- one\n- two\n\nBest regards,\nTom Hill\nNorda\n\n> old mail\n> more";
        assert_eq!(
            kinds(t, true),
            [
                (Subject, "Figures"),
                (Greeting, "Hi Anna,"),
                (Paragraph, "Please call me."),
                (ListItem, "one"),
                (ListItem, "two"),
                (Closing, "Best regards,"),
                (Signature, "Tom Hill\nNorda"),
                (Quoted, "> old mail\n> more"),
            ]
        );
    }

    #[test]
    fn greeting_and_body_in_one_paragraph_and_no_closing() {
        use BlockKind::*;
        assert_eq!(
            kinds("Mark,\nI need the figures.\n\nIvan", true),
            [
                (Greeting, "Mark,"),
                (Paragraph, "I need the figures."),
                (Signature, "Ivan"),
            ]
        );
        let t = "Hi Mia,\n\nCan you help?\n\nThanks a lot, they looked great!\nBen";
        assert_eq!(kinds(t, true)[2].0, Closing);
        // One paragraph is a text, not a signature.
        assert_eq!(kinds("Call me", true), [(Paragraph, "Call me")]);
    }

    #[test]
    fn document_blocks() {
        use BlockKind::*;
        let t = "# Costs\n\nPrinter costs in 2025\n\nThe text.\n\n```\nlet x = 1;\n\nlet y;\n```\n\n| a | b |\n|---|---|\n\n1. First\n   goes on\n2) Second";
        assert_eq!(
            kinds(t, false),
            [
                (Heading, "Costs"),
                (Heading, "Printer costs in 2025"),
                (Paragraph, "The text."),
                (Code, "```\nlet x = 1;\n\nlet y;\n```"),
                (Code, "| a | b |\n|---|---|"),
                (ListItem, "First\n   goes on"),
                (ListItem, "Second"),
            ]
        );
        // An open fence goes to the end of the text.
        assert_eq!(kinds("```\ncode", false), [(Code, "```\ncode")]);
        // A single line is the text to check.
        assert_eq!(kinds("we will go", false), [(Paragraph, "we will go")]);
    }

    #[test]
    fn periods_that_do_not_end_a_sentence() {
        for one in [
            "We use tools, e.g. editors, i.e. Programs.",
            "Dr. Smith and J. Smith met Ms. Berg.",
            "It costs 3.5 euros at 10.30 today.",
            "See example.org/a.b for more.",
            "He asked \"Is it ready?\" and left.",
            "Well... maybe later.",
            "Bring pens, paper, etc. to the room.",
            "Use `a. B` here.",
        ] {
            assert_eq!(sents(one), [one]);
        }
        assert_eq!(
            sents("It is 3.5. We left. then we ran! Ok?"),
            ["It is 3.5.", "We left.", "then we ran!", "Ok?"]
        );
        assert_eq!(sents("Pens, etc. We left."), ["Pens, etc.", "We left."]);
        assert_eq!(sents("It is you and I. We left.").len(), 2);
        assert_eq!(sents("He said “Go.” We left.").len(), 2);
        assert_eq!(sents("Meet in building B. The room is open.").len(), 2);
    }

    #[test]
    fn short_lines_are_not_joined_but_wrapped_lines_are() {
        assert_eq!(
            sents("Norda Ltd\nMain Street 5\nHamburg"),
            ["Norda Ltd", "Main Street 5", "Hamburg"]
        );
        let wrapped = "We are close to finishing the new safety manual for the\nworkshop and Anna will read it.";
        assert_eq!(sents(wrapped), [wrapped]);
        assert_eq!(
            sents("We will go\nto the office."),
            ["We will go\nto the office."]
        );
    }

    #[test]
    fn words_and_opaque_parts() {
        use WordKind::*;
        assert_eq!(
            tokens("Don’t e-mail olga@example.org, see https://a.b/c?d=1 or /etc/hosts."),
            [
                ("Don’t", Word),
                ("e-mail", Word),
                ("olga@example.org", Opaque),
                ("see", Word),
                ("https://a.b/c?d=1", Opaque),
                ("or", Word),
                ("/etc/hosts", Opaque),
            ]
        );
        assert_eq!(
            tokens(
                "On 2026-05-14 and 12/05/2026, 1,200.50 and/or Q3 (e.g. `x y`) [the guide](a/b.md)."
            ),
            [
                ("On", Word),
                ("2026-05-14", Number),
                ("and", Word),
                ("12/05/2026", Number),
                ("1,200.50", Number),
                ("and", Word),
                ("or", Word),
                ("Q3", Number),
                ("e.g", Word),
                ("`x y`", Opaque),
                ("the", Word),
                ("guide", Word),
                ("(a/b.md)", Opaque),
            ]
        );
        let t = "See a@b.c now.";
        let d = Document::parse(t, false);
        assert_eq!(d.sentences().next().unwrap().1.len(), 2);
        assert_eq!(d.stats().words, 2);
    }

    #[test]
    fn skipped_blocks_are_not_counted() {
        let t = "Subject: A long subject\n\nHi Anna,\n\nWe left.\n\nBest regards,\nTom\n\n> We came here before.";
        let s = Document::parse(t, true).stats();
        assert_eq!((s.sentences, s.words), (1, 2));
    }

    #[test]
    fn positions_survive_crlf_emoji_and_typographic_quotes() {
        let t = "Hi 👋 Anna,\r\n\r\nWe “can’t” go 🎉.\r\nBring naïve résumés.\r\n";
        let map = CharMap::new(t);
        let chars: Vec<char> = t.chars().collect();
        let d = Document::parse(t, false);
        let mut n = 0;
        for (_, s) in d.sentences() {
            for span in s.words.iter().map(|w| &w.span).chain([&s.span]) {
                let (a, b) = (map.char_at(span.start), map.char_at(span.end));
                let by_chars: String = chars[a..b].iter().collect();
                assert_eq!(by_chars, t[span.clone()]);
                assert_eq!((map.byte_at(a), map.byte_at(b)), (span.start, span.end));
                n += 1;
            }
        }
        assert!(n > 8);
    }

    #[test]
    fn syllable_counts() {
        for (w, n) in [
            ("the", 1),
            ("make", 1),
            ("table", 2),
            ("moved", 1),
            ("needed", 2),
            ("makes", 1),
            ("boxes", 2),
            ("people", 2),
            ("utilize", 3),
            ("information", 4),
            ("q3", 1),
        ] {
            assert_eq!(syllables(w), n, "{w}");
        }
    }

    #[test]
    fn grade_is_low_for_simple_and_high_for_heavy_text() {
        let g = |t| Document::parse(t, false).stats().grade;
        assert!(g("We went home. It was late.") < 3.0);
        assert!(
            g(
                "The implementation of the utilization of the organizational documentation infrastructure necessitates considerable deliberation."
            ) > 15.0
        );
        assert_eq!(g("> only a quote"), 0.0);
    }
}
