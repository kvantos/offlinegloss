//! 008 T013: the rules against the expected findings of the writing evaluation set
//! (SC-002). Spelling is left out: CI has no English–English dictionary.

use offlinegloss_core::write::eval::eval_set;
use offlinegloss_core::write::{CheckRequest, Speller, WriteSettings, check_rules};

#[test]
fn rules_find_what_the_evaluation_set_expects() {
    let set = eval_set();
    let (mut expected, mut hit, mut reported, mut wrong) = (0, 0, 0, 0);
    let mut log = String::new();
    for t in &set.texts {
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
    use offlinegloss_core::write::eval::Set;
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
