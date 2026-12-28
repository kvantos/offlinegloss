//! Damages clean texts the way OCR does, with fixed seeds, and remembers what was done
//! (011 T031, research R1).

/// How the ends of paragraphs survived.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kept {
    BlankLines,
    Indents,
    Nothing,
}

/// A small generator of numbers that look random; the same for the same seed.
pub struct Random(u64);

impl Random {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    pub fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % n
    }

    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
}

#[derive(Debug, Default)]
pub struct Damaged {
    pub text: String,
    /// Lines of the text, from 1, and whether they begin a paragraph.
    pub lines: Vec<(usize, bool)>,
    /// Page numbers and scraps.
    pub junk: Vec<usize>,
    /// Lines that end in a hyphen, and whether the word was split there.
    pub hyphens: Vec<(usize, bool)>,
}

const SCRAPS: &[&str] = &[
    "|",
    "= === \"|",
    "‘ .",
    "!\\",
    "*",
    "© ‚",
    "° = ©",
    "а |",
    "._ „",
    "~ ^",
    "|| -",
    ". -",
    "|| |",
    "№",
    "_ _",
    "»",
    "- .",
    "5 |",
    "/ ,",
    "X >",
    "|_|",
    "°° o",
];

fn vowel(c: char) -> bool {
    "аеёиоуыэюяaeiouy".contains(c)
}

/// The longest beginning of `w` that fits into `room` with a hyphen after it.
fn cut(w: &[char], room: usize) -> Option<usize> {
    let end = w.iter().rposition(|c| c.is_alphabetic())? + 1;
    (2..end.saturating_sub(1)).rev().find(|&i| {
        i < room
            && w[..end].iter().all(|c| c.is_alphabetic())
            && w[..i].iter().any(|c| vowel(*c))
            && w[i..end].iter().any(|c| vowel(*c))
            && !"ьъй".contains(w[i])
    })
}

/// The lines of one paragraph, with the kind of hyphen they end in.
fn wrap(p: &str, width: usize, spaces: bool) -> Vec<(String, Option<bool>)> {
    if !spaces {
        let all: Vec<char> = p.chars().collect();
        return all
            .chunks(width)
            .map(|c| (c.iter().collect(), None))
            .collect();
    }
    let mut out = Vec::new();
    let mut line = String::new();
    for w in p.split_whitespace() {
        let mut w: Vec<char> = w.chars().collect();
        loop {
            let used = line.chars().count() + usize::from(!line.is_empty());
            let room = width.saturating_sub(used);
            let space = if line.is_empty() { "" } else { " " };
            if w.len() <= room {
                line.push_str(space);
                line.extend(&w);
                break;
            }
            let own = (1..w.len().min(room))
                .rev()
                .find(|&i| w[i] == '-' && w[i - 1].is_alphabetic());
            let mut hyphen = None;
            if let Some(i) = own {
                line.push_str(space);
                line.extend(w.drain(..=i));
                hyphen = Some(false);
            } else if let Some(i) = cut(&w, room) {
                line.push_str(space);
                line.extend(w.drain(..i));
                line.push('-');
                hyphen = Some(true);
            }
            out.push((std::mem::take(&mut line), hyphen));
        }
    }
    if !line.is_empty() {
        out.push((line, None));
    }
    out
}

/// `paragraphs` as a scan with `width` characters in a line, a page number after every 30
/// lines and scraps in between.
pub fn damage(paragraphs: &[&str], seed: u64, width: usize, kept: Kept, spaces: bool) -> Damaged {
    let mut rng = Random::new(seed);
    let mut d = Damaged::default();
    let mut out: Vec<String> = Vec::new();
    let mut page = 3 + rng.below(80);
    let mut n = 0;
    for p in paragraphs {
        for (i, (line, hyphen)) in wrap(p, width, spaces).into_iter().enumerate() {
            if n > 0 && n % 30 == 0 {
                let number = [
                    format!("{page}"),
                    format!("— {page} —"),
                    format!("- {page} -"),
                ];
                out.push(String::new());
                out.push(number[rng.below(3)].clone());
                d.junk.push(out.len());
                out.push(String::new());
                page += 1;
            } else if rng.chance(3) {
                let blank = rng.chance(60);
                if blank {
                    out.push(String::new());
                }
                for _ in 0..=rng.below(2) {
                    out.push(SCRAPS[rng.below(SCRAPS.len())].to_owned());
                    d.junk.push(out.len());
                }
                if blank {
                    out.push(String::new());
                }
            }
            let indent = if i == 0 && kept == Kept::Indents {
                "   "
            } else {
                ""
            };
            out.push(format!("{indent}{line}"));
            d.lines.push((out.len(), i == 0));
            if let Some(split) = hyphen {
                d.hyphens.push((out.len(), split));
            }
            n += 1;
        }
        if kept == Kept::BlankLines {
            out.push(String::new());
        }
    }
    d.text = out.join("\n") + "\n";
    d
}
