//! `dictbuild verify`: lookup quality against the hand-written sets in
//! `data/` using the installed (real) dictionaries — SC-002 and SC-003.

use offlinegloss_core::dict::lookup::lookup;
use offlinegloss_core::dict::registry::OpenDict;
use offlinegloss_core::dict::{EntryHit, LookupQuery};
use offlinegloss_core::lang::Lang;
use offlinegloss_core::normalize::normalize_key;

pub const RU_FORMS: &str = include_str!("../data/ru_forms_100.tsv");
pub const ZH_PINYIN: &str = include_str!("../data/zh_pinyin_100.tsv");

/// SC-002: at least 95 of 100 forms resolve to the right lemma.
pub const RU_REQUIRED: usize = 95;
/// SC-003: the word is in the first 5 results for at least 90 of 100.
pub const ZH_REQUIRED: usize = 90;
const ZH_TOP: usize = 5;

/// `(query, expected)` pairs of a TSV set (comments and blank lines skipped).
pub fn pairs(tsv: &str) -> Vec<(&str, &str)> {
    tsv.lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .filter_map(|l| l.split_once('\t'))
        .map(|(q, e)| (q.trim(), e.trim()))
        .collect()
}

#[derive(Debug, Default)]
pub struct SetResult {
    pub passed: usize,
    pub total: usize,
    pub failures: Vec<String>,
}

fn same(a: &str, b: &str) -> bool {
    normalize_key(a) == normalize_key(b)
}

fn mentions(hit: &EntryHit, word: &str) -> bool {
    same(&hit.entry.headword, word) || hit.entry.variants.iter().any(|v| same(v, word))
}

/// A form resolves correctly when the expected lemma is among the
/// best-ranked hits (an ambiguous form may have several equally good lemmas).
pub fn check_ru(dicts: &[OpenDict]) -> anyhow::Result<SetResult> {
    let mut r = SetResult::default();
    for (form, lemma) in pairs(RU_FORMS) {
        r.total += 1;
        let mut q = LookupQuery::new(form);
        q.lang = Some(Lang::Ru);
        let res = lookup(dicts, &q)?;
        let best = res.hits.iter().map(|h| h.matched.rank()).min();
        let ok = res
            .hits
            .iter()
            .filter(|h| Some(h.matched.rank()) == best)
            .any(|h| mentions(h, lemma));
        if ok {
            r.passed += 1;
        } else {
            let got: Vec<&str> = res
                .hits
                .iter()
                .take(3)
                .map(|h| h.entry.headword.as_str())
                .collect();
            r.failures.push(format!(
                "{form} → expected {lemma}, got [{}]",
                got.join(", ")
            ));
        }
    }
    Ok(r)
}

/// The intended word must be among the first 5 distinct headwords.
pub fn check_zh(dicts: &[OpenDict]) -> anyhow::Result<SetResult> {
    let mut r = SetResult::default();
    for (pinyin, word) in pairs(ZH_PINYIN) {
        r.total += 1;
        let mut q = LookupQuery::new(pinyin);
        q.lang = Some(Lang::Zh);
        let res = lookup(dicts, &q)?;
        let mut top: Vec<&EntryHit> = Vec::new();
        for h in &res.hits {
            if !top.iter().any(|t| t.entry.headword == h.entry.headword) {
                top.push(h);
            }
            if top.len() == ZH_TOP {
                break;
            }
        }
        if top.iter().any(|h| mentions(h, word)) {
            r.passed += 1;
        } else {
            let got: Vec<&str> = top.iter().map(|h| h.entry.headword.as_str()).collect();
            r.failures.push(format!(
                "{pinyin} → expected {word}, got [{}]",
                got.join(", ")
            ));
        }
    }
    Ok(r)
}

/// Runs both sets, prints a report; `Ok(false)` if a criterion is missed.
pub fn verify(dicts: &[OpenDict]) -> anyhow::Result<bool> {
    let mut all_ok = true;
    for (name, sc, required, res) in [
        (
            "Russian forms → lemma",
            "SC-002",
            RU_REQUIRED,
            check_ru(dicts)?,
        ),
        (
            "toneless pinyin → word (top 5)",
            "SC-003",
            ZH_REQUIRED,
            check_zh(dicts)?,
        ),
    ] {
        let ok = res.passed >= required;
        all_ok &= ok;
        println!(
            "{sc} {name}: {}/{} (need {required}) {}",
            res.passed,
            res.total,
            if ok { "PASS" } else { "FAIL" }
        );
        for f in &res.failures {
            println!("  ✗ {f}");
        }
    }
    Ok(all_ok)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sets_have_100_unique_queries() {
        for set in [RU_FORMS, ZH_PINYIN] {
            let p = pairs(set);
            assert_eq!(p.len(), 100);
            let mut q: Vec<_> = p.iter().map(|x| x.0).collect();
            q.sort();
            q.dedup();
            assert_eq!(q.len(), 100);
        }
    }

    #[test]
    fn fixtures_score() {
        let t = offlinegloss_core::test_util::TestData::with_fixtures();
        let d = offlinegloss_core::dict::registry::open_enabled(&t.db(), &t.paths, &[]).unwrap();
        // The tiny fixtures contain книга (книгами, книгу) and 图书馆 only.
        assert_eq!(check_ru(&d).unwrap().passed, 2);
        assert_eq!(check_zh(&d).unwrap().passed, 1);
    }
}
