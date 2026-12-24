//! CC-CEDICT converter: `Traditional Simplified [pin1 yin1] /gloss 1/gloss 2/`.

use std::io::BufRead;

use offlinegloss_core::dict::ogdict::KeySpec;
use offlinegloss_core::dict::{Entry, EntryBody, Sense};

/// One converted entry plus its extra lookup keys.
pub type Converted = (Entry, Vec<KeySpec>);

/// Parses one CEDICT line; `None` for comments, blank or malformed lines.
pub fn parse_line(line: &str) -> Option<Converted> {
    let line = line.trim_end();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let (trad, rest) = line.split_once(' ')?;
    let (simp, rest) = rest.split_once(' ')?;
    let rest = rest.strip_prefix('[')?;
    let (pinyin, rest) = rest.split_once(']')?;
    let glosses = rest.trim().strip_prefix('/')?.strip_suffix('/')?;

    let mut senses = Vec::new();
    let mut notes = Vec::new();
    for g in glosses.split('/').map(str::trim).filter(|g| !g.is_empty()) {
        if g.starts_with("CL:") {
            notes.push(g.to_owned());
        } else {
            senses.push(Sense {
                gloss: g.to_owned(),
                tags: vec![],
                synonyms: vec![],
                examples: vec![],
            });
        }
    }
    if senses.is_empty() {
        return None;
    }
    let entry = Entry {
        headword: simp.to_owned(),
        variants: if trad != simp {
            vec![trad.to_owned()]
        } else {
            vec![]
        },
        pron: Some(numbered_to_marks(pinyin)),
        pos: None,
        body: EntryBody::Structured {
            senses,
            notes: (!notes.is_empty()).then(|| notes.join("; ")),
        },
    };
    Some((entry, vec![KeySpec::pinyin(pinyin)]))
}

/// Converts a whole CEDICT file in source order.
pub fn convert(
    input: impl BufRead,
    mut sink: impl FnMut(Converted) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    for line in input.lines() {
        if let Some(c) = parse_line(&line?) {
            sink(c)?;
        }
    }
    Ok(())
}

/// `tu2 shu1 guan3` → `tú shū guǎn`; `lu:4` → `lǜ`; neutral tone (5) and
/// non-syllables (`，`, `A`, `xx5`) are kept without marks.
pub fn numbered_to_marks(pinyin: &str) -> String {
    pinyin
        .split(' ')
        .map(syllable_to_marks)
        .collect::<Vec<_>>()
        .join(" ")
}

fn syllable_to_marks(syl: &str) -> String {
    let (base, tone) = match syl.char_indices().last() {
        Some((i, c @ '1'..='5')) => (&syl[..i], c as u32 - '0' as u32),
        _ => (syl, 5),
    };
    let base = base.replace("u:", "ü").replace("U:", "Ü").replace('v', "ü");
    if tone == 5 {
        return base;
    }
    let chars: Vec<char> = base.chars().collect();
    let lower: Vec<char> = chars
        .iter()
        .map(|c| c.to_lowercase().next().unwrap_or(*c))
        .collect();
    // Placement rules: a or e takes the mark; in "ou" the o; otherwise the last vowel.
    let pos = lower
        .iter()
        .position(|&c| c == 'a' || c == 'e')
        .or_else(|| lower.windows(2).position(|w| w == ['o', 'u']))
        .or_else(|| lower.iter().rposition(|c| "iouü".contains(*c)));
    let Some(pos) = pos else {
        return base;
    };
    let marked = mark(chars[pos], tone);
    chars
        .iter()
        .enumerate()
        .map(|(i, &c)| if i == pos { marked } else { c })
        .collect()
}

fn mark(c: char, tone: u32) -> char {
    const TABLE: [(char, [char; 4]); 12] = [
        ('a', ['ā', 'á', 'ǎ', 'à']),
        ('e', ['ē', 'é', 'ě', 'è']),
        ('i', ['ī', 'í', 'ǐ', 'ì']),
        ('o', ['ō', 'ó', 'ǒ', 'ò']),
        ('u', ['ū', 'ú', 'ǔ', 'ù']),
        ('ü', ['ǖ', 'ǘ', 'ǚ', 'ǜ']),
        ('A', ['Ā', 'Á', 'Ǎ', 'À']),
        ('E', ['Ē', 'É', 'Ě', 'È']),
        ('I', ['Ī', 'Í', 'Ǐ', 'Ì']),
        ('O', ['Ō', 'Ó', 'Ǒ', 'Ò']),
        ('U', ['Ū', 'Ú', 'Ǔ', 'Ù']),
        ('Ü', ['Ǖ', 'Ǘ', 'Ǚ', 'Ǜ']),
    ];
    TABLE
        .iter()
        .find(|(b, _)| *b == c)
        .map_or(c, |(_, m)| m[tone as usize - 1])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinyin_marks() {
        assert_eq!(numbered_to_marks("tu2 shu1 guan3"), "tú shū guǎn");
        assert_eq!(numbered_to_marks("lu:4"), "lǜ");
        assert_eq!(numbered_to_marks("gou3"), "gǒu");
        assert_eq!(numbered_to_marks("dui4"), "duì");
        assert_eq!(numbered_to_marks("liu2"), "liú");
        assert_eq!(numbered_to_marks("ma5"), "ma");
        assert_eq!(numbered_to_marks("Bei3 jing1"), "Běi jīng");
        assert_eq!(numbered_to_marks("r5"), "r");
        assert_eq!(numbered_to_marks("A A zhi4"), "A A zhì");
    }

    #[test]
    fn parses_entry() {
        let (e, keys) =
            parse_line("圖書館 图书馆 [tu2 shu1 guan3] /library/CL:家[jia1],個|个[ge4]/").unwrap();
        assert_eq!(e.headword, "图书馆");
        assert_eq!(e.variants, ["圖書館"]);
        assert_eq!(e.pron.as_deref(), Some("tú shū guǎn"));
        let EntryBody::Structured { senses, notes } = e.body else {
            panic!()
        };
        assert_eq!(senses.len(), 1);
        assert_eq!(senses[0].gloss, "library");
        assert_eq!(notes.as_deref(), Some("CL:家[jia1],個|个[ge4]"));
        assert_eq!(keys.len(), 1);
    }

    #[test]
    fn same_trad_simp_has_no_variant() {
        let (e, _) = parse_line("书 书 [shu1] /book/").unwrap();
        assert!(e.variants.is_empty());
    }

    #[test]
    fn skips_comments_and_garbage() {
        assert!(parse_line("# CC-CEDICT").is_none());
        assert!(parse_line("").is_none());
        assert!(parse_line("broken line").is_none());
        assert!(parse_line("一 一 [yi1] /CL:個/").is_none());
    }
}
