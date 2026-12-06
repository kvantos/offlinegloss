//! `dictbuild bench`: lookup latency over the installed dictionaries (SC-001).

use std::time::{Duration, Instant};

use offlinegloss_core::dict::LookupQuery;
use offlinegloss_core::dict::lookup::lookup;
use offlinegloss_core::dict::registry::open_enabled;
use offlinegloss_core::paths::Paths;
use offlinegloss_core::userdata::db::UserDb;

use crate::verify::{RU_FORMS, ZH_PINYIN, pairs};

pub const FIRST_LIMIT: Duration = Duration::from_secs(1);
pub const P95_LIMIT: Duration = Duration::from_millis(100);
const QUERIES: usize = 1000;

/// A deterministic mix: forms, lemmas, pinyin, hanzi, English words,
/// prefixes and misspellings (the not-found path with suggestions).
pub fn query_mix() -> Vec<String> {
    let mut base: Vec<String> = Vec::new();
    for (q, e) in pairs(RU_FORMS).into_iter().chain(pairs(ZH_PINYIN)) {
        base.push(q.to_owned());
        base.push(e.to_owned());
    }
    for w in [
        "library",
        "book",
        "water",
        "house",
        "beautiful",
        "to run",
        "computer",
        "librar",
        "bok",
    ] {
        base.push(w.to_owned());
    }
    for (q, _) in pairs(RU_FORMS).iter().step_by(10) {
        base.push(format!("{q}щ")); // not found → shortened prefix suggestions
    }
    base.iter().cycle().take(QUERIES).cloned().collect()
}

pub struct BenchResult {
    pub dictionaries: usize,
    pub first: Duration,
    pub p50: Duration,
    pub p95: Duration,
    pub max: Duration,
}

pub fn bench(paths: &Paths) -> anyhow::Result<BenchResult> {
    // "First lookup after start": open user.db and the dictionaries, then look up.
    let start = Instant::now();
    let db = UserDb::open(&paths.user_db())?;
    let dicts = open_enabled(&db, paths, &[])?;
    lookup(&dicts, &LookupQuery::new("图书馆"))?;
    let first = start.elapsed();

    let mut times = Vec::with_capacity(QUERIES);
    for q in query_mix() {
        let t = Instant::now();
        lookup(&dicts, &LookupQuery::new(&q))?;
        times.push(t.elapsed());
    }
    times.sort();
    let pct = |p: usize| times[(times.len() * p / 100).min(times.len() - 1)];
    Ok(BenchResult {
        dictionaries: dicts.len(),
        first,
        p50: pct(50),
        p95: pct(95),
        max: *times.last().expect("non-empty"),
    })
}

pub fn report(r: &BenchResult) -> bool {
    let ok_first = r.first < FIRST_LIMIT;
    let ok_p95 = r.p95 < P95_LIMIT;
    let verdict = |ok| if ok { "PASS" } else { "FAIL" };
    println!("dictionaries enabled: {}", r.dictionaries);
    println!(
        "SC-001 first lookup: {:.1} ms (limit 1000 ms) {}",
        ms(r.first),
        verdict(ok_first)
    );
    println!(
        "SC-001 {QUERIES} lookups: p50 {:.2} ms, p95 {:.2} ms (limit 100 ms), max {:.2} ms {}",
        ms(r.p50),
        ms(r.p95),
        ms(r.max),
        verdict(ok_p95)
    );
    ok_first && ok_p95
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mix_is_deterministic_and_complete() {
        let a = query_mix();
        assert_eq!(a.len(), QUERIES);
        assert_eq!(a, query_mix());
    }

    #[test]
    fn bench_runs_on_fixtures() {
        let t = offlinegloss_core::test_util::TestData::with_fixtures();
        let r = bench(&t.paths).unwrap();
        assert_eq!(r.dictionaries, 3);
        assert!(r.p50 <= r.p95 && r.p95 <= r.max);
    }
}
