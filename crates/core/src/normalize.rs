//! Index/query key normalization (research.md R3).

use unicode_normalization::UnicodeNormalization;

const COMBINING_GRAVE: char = '\u{0300}';
const COMBINING_ACUTE: char = '\u{0301}';
const COMBINING_DIAERESIS: char = '\u{0308}';

/// Normalized lookup key: NFC, lowercase, whitespace collapsed, Russian stress
/// marks (combining acute/grave) removed, `ё` folded to `е`.
pub fn normalize_key(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut prev: Option<char> = None;
    for c in text.nfd() {
        match c {
            COMBINING_ACUTE | COMBINING_GRAVE => continue,
            COMBINING_DIAERESIS if matches!(prev, Some('е' | 'Е')) => continue,
            _ => {}
        }
        out.push(c);
        prev = Some(c);
    }
    let composed: String = out.nfc().collect::<String>().to_lowercase();
    composed.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Toneless pinyin key: `tú shū guǎn`, `tu2 shu1 guan3`, `TuShuGuan` → `tushuguan`;
/// `ü`, `u:` and `v` all become `v`. Returns `None` if the text contains
/// letters that cannot be pinyin (e.g. Han or Cyrillic).
pub fn pinyin_key(text: &str) -> Option<String> {
    let mut out = String::with_capacity(text.len());
    let chars: Vec<char> = text.nfd().flat_map(char::to_lowercase).collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        match c {
            'u' if next == Some(COMBINING_DIAERESIS) || next == Some(':') => {
                out.push('v');
                i += 1;
            }
            'a'..='z' => out.push(c),
            '0'..='5' | ' ' | '\'' | '’' | '-' | '·' | '\t' => {}
            c if ('\u{0300}'..='\u{036F}').contains(&c) => {}
            _ => return None,
        }
        i += 1;
    }
    (!out.is_empty()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use unicode_normalization::UnicodeNormalization;

    #[test]
    fn case_and_whitespace() {
        assert_eq!(normalize_key("  Library  Card "), "library card");
        assert_eq!(normalize_key("ЁЛКА"), "елка");
    }

    #[test]
    fn nfc_and_nfd_inputs_are_equal() {
        let nfd: String = "ёлка".nfd().collect();
        assert_eq!(normalize_key(&nfd), normalize_key("ёлка"));
        assert_eq!(normalize_key("ёлка"), "елка");
        assert_eq!(normalize_key("елка"), "елка");
    }

    #[test]
    fn stress_marks_removed() {
        assert_eq!(normalize_key("кни́га"), "книга");
        assert_eq!(normalize_key("ё́лка"), "елка");
    }

    #[test]
    fn short_i_is_kept() {
        assert_eq!(normalize_key("Чайка"), "чайка");
        assert_ne!(normalize_key("мой"), normalize_key("мои"));
    }

    #[test]
    fn han_untouched() {
        assert_eq!(normalize_key("图书馆"), "图书馆");
        assert_eq!(normalize_key("圖書館"), "圖書館");
    }

    #[test]
    fn pinyin_variants() {
        for q in [
            "tú shū guǎn",
            "tu2 shu1 guan3",
            "TuShuGuan",
            "tushuguan",
            "tú'shū'guǎn",
        ] {
            assert_eq!(pinyin_key(q).as_deref(), Some("tushuguan"), "{q}");
        }
        for q in ["lü4", "lu:4", "lv4", "lǜ"] {
            assert_eq!(pinyin_key(q).as_deref(), Some("lv"), "{q}");
        }
    }

    #[test]
    fn pinyin_rejects_non_latin() {
        assert_eq!(pinyin_key("图书馆"), None);
        assert_eq!(pinyin_key("книга"), None);
        assert_eq!(pinyin_key("123"), None);
    }
}
