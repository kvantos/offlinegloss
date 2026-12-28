//! 008 T013: the rules against the expected findings of the writing evaluation set
//! (SC-002). Spelling is left out: CI has no English–English dictionary.

use offlinegloss_core::write::eval::{Set, eval_set};
use offlinegloss_core::write::{CheckRequest, Speller, WriteSettings, check_rules};

#[test]
fn rules_find_what_the_evaluation_set_expects() {
    let set = eval_set();
    let (mut expected, mut hit, mut reported, mut wrong) = (0, 0, 0, 0);
    let mut log = String::new();
    // Long texts have no expected rule findings; they are for the model part (010).
    for t in set.texts.iter().filter(|t| t.set != Set::Long) {
        let mut req = CheckRequest::new(t.text.clone());
        req.intent = Some(t.intent);
        let r = check_rules(&req, &WriteSettings::default(), &Speller::default()).unwrap();
        let mut left = r.findings;
        reported += left.len();
        expected += t.rules.len();
        for e in &t.rules {
            let at = left.iter().position(|f| {
                f.rule == e.rule
                    && match f.places.first() {
                        None => e.at.is_empty(),
                        Some(_) if e.at.is_empty() => false,
                        Some(_) => f.places.iter().any(|p| p.quote.starts_with(&e.at)),
                    }
            });
            match at {
                Some(i) => {
                    left.remove(i);
                    hit += 1;
                }
                None => log += &format!("{}: missed {} {:?}\n", t.id, e.rule, e.at),
            }
        }
        wrong += left.len();
        for f in left {
            log += &format!("{}: not expected {} {:?}\n", t.id, f.rule, f.places);
        }
    }
    println!("found {hit} of {expected}; {wrong} of {reported} reported are wrong\n{log}");
    assert!(
        hit * 100 >= expected * 95,
        "found {hit} of {expected}\n{log}"
    );
    assert!(wrong * 100 <= reported * 10, "{wrong} of {reported}\n{log}");
}

#[test]
fn evaluation_set_has_the_texts_the_spec_asks_for() {
    use offlinegloss_core::write::Intent;
    let set = eval_set();
    assert!(set.texts.len() >= 40);
    let complete = set
        .texts
        .iter()
        .filter(|t| t.missing.is_empty() && t.tone_fits)
        .count();
    assert!(complete >= 10, "{complete}");
    for i in Intent::ALL {
        for s in [Set::Dev, Set::HeldOut] {
            assert!(
                set.texts.iter().any(|t| t.intent == i && t.set == s),
                "{i:?} {s:?}"
            );
        }
    }
    for t in &set.texts {
        for m in &t.missing {
            assert!(t.intent.parts().contains(&m.as_str()), "{} {m}", t.id);
        }
    }

    // 010 FR-028: at least 6 long texts of 10,000 to 30,000 characters, at least 2 complete;
    // the planted sentences and sections are in them.
    let long: Vec<_> = set.texts.iter().filter(|t| t.set == Set::Long).collect();
    assert!(long.len() >= 6);
    assert!(
        long.iter()
            .filter(|t| t.missing.is_empty() && t.tone_fits && t.overlaps.is_empty())
            .count()
            >= 2
    );
    for t in &long {
        let chars = t.text.chars().count();
        assert!((10_000..=30_000).contains(&chars), "{} {chars}", t.id);
        for s in &t.planted_tone {
            assert!(t.text.contains(s.as_str()), "{} {s}", t.id);
        }
        for [a, b] in &t.overlaps {
            assert!(
                t.text.contains(&format!("# {a}\n")) && t.text.contains(&format!("# {b}\n")),
                "{}",
                t.id
            );
        }
    }
}

/// The sections named in the set exist, and core compares them.
#[test]
fn overlap_cases_name_sections_of_their_text() {
    use offlinegloss_core::write::analyze::Checked;
    for c in eval_set().overlaps {
        assert!(Checked::new(&c.text, false).has_sections(), "{}", c.id);
        for h in c.overlap.iter().flatten() {
            assert!(c.text.contains(&format!("\n## {h}\n")), "{}: {h}", c.id);
        }
    }
}

/// 011 T029: the long texts without headings are the same texts.
#[test]
fn long_texts_without_headings() {
    use offlinegloss_core::write::eval::without_headings;
    for t in eval_set().texts.iter().filter(|t| t.set == Set::Long) {
        let (plain, sections) = without_headings(t);
        assert!(plain.text.lines().all(|l| !l.starts_with('#')), "{}", t.id);
        let sentences = |s: &str| {
            let mut s = s.lines().filter(|l| !l.starts_with('#') && !l.is_empty());
            s.by_ref().map(str::to_owned).collect::<Vec<_>>()
        };
        assert_eq!(sentences(&plain.text), sentences(&t.text), "{}", t.id);
        let chars: Vec<char> = plain.text.chars().collect();
        assert_eq!(sections.last().unwrap().0.end, chars.len());
        for (r, h) in &sections {
            let part: String = chars[r.clone()].iter().collect();
            assert!(!part.starts_with('\n') && !part.is_empty(), "{h}");
        }
        for h in t.overlaps.iter().flatten() {
            assert!(sections.iter().any(|(_, s)| s == h), "{}: {h}", t.id);
        }
        for p in &t.planted_tone {
            assert!(plain.text.contains(p.as_str()), "{}: {p}", t.id);
        }
    }
}
