//! 008 US4: own words and dismissed findings (research R6, data-model.md §5).

use offlinegloss_core::test_util::TestData;
use offlinegloss_core::userdata::write_marks::{
    Marks, add_words, clear_dismissed, count_dismissed, dismiss, own_words, remove_words, restore,
};
use offlinegloss_core::write::review::{Sentences, hide};
use offlinegloss_core::write::{CheckRequest, Finding, Speller, WriteSettings, check_rules};

const MAIL: &str = "Hi Anna,\n\nWe utilize the new contract. We left early.\n\nBye,\nTom";

fn found(text: &str) -> Vec<Finding> {
    let req = CheckRequest {
        profile: Some(offlinegloss_core::write::Profile::Email),
        ..CheckRequest::new(text)
    };
    check_rules(&req, &WriteSettings::default(), &Speller::default())
        .unwrap()
        .findings
}

fn rule<'a>(f: &'a [Finding], rule: &str) -> &'a Finding {
    f.iter().find(|f| f.rule == rule).unwrap()
}

/// Dismisses a finding of `text` at its first place.
fn dismiss_in(t: &TestData, text: &str, name: &str) {
    let f = found(text);
    let f = rule(&f, name);
    let id = Sentences::new(text, true).identity(f, f.places.first());
    dismiss(&t.db(), &id).unwrap();
}

/// Rules still shown for `text`, and how many are hidden.
fn shown(t: &TestData, text: &str) -> (Vec<String>, usize) {
    let mut f = found(text);
    let n = hide(text, true, &mut f, &Marks::load(&t.db()).unwrap(), false);
    (f.into_iter().map(|f| f.rule).collect(), n)
}

#[test]
fn a_dismissed_finding_stays_hidden_until_its_sentence_changes() {
    let t = TestData::new();
    let before = shown(&t, MAIL);
    assert_eq!(before.1, 0);
    assert!(before.0.contains(&"simpler_word".into()) && before.0.contains(&"no_subject".into()));
    dismiss_in(&t, MAIL, "simpler_word");

    let (rules, n) = shown(&t, MAIL);
    assert_eq!((rules.contains(&"simpler_word".into()), n), (false, 1));
    assert_eq!(rules.len(), before.0.len() - 1);
    // Edits in other sentences, other spacing and capitals.
    let other = MAIL.replace("We left early", "Ben stayed");
    assert_eq!(shown(&t, &other).1, 1);
    assert_eq!(shown(&t, &MAIL.replace("utilize the", "UTILIZE\nthe")).1, 1);
    // The sentence itself, and the same word in another sentence.
    assert_eq!(shown(&t, &MAIL.replace("new contract", "contract")).1, 0);
    assert_eq!(
        shown(&t, &MAIL.replace("We left early", "We utilize it")).1,
        1
    );

    // About the whole text: another rule of the same category stays.
    dismiss_in(&t, MAIL, "no_subject");
    assert_eq!(shown(&t, MAIL).1, 2);

    // Shown on request, then restored.
    let mut f = found(MAIL);
    let marks = Marks::load(&t.db()).unwrap();
    assert_eq!(hide(MAIL, true, &mut f, &marks, true), 2);
    assert!(rule(&f, "simpler_word").hidden);
    let f = rule(&f, "simpler_word");
    let id = Sentences::new(MAIL, true).identity(f, f.places.first());
    assert!(restore(&t.db(), &id).unwrap() && !restore(&t.db(), &id).unwrap());
    assert_eq!(shown(&t, MAIL).1, 1);
    assert_eq!(count_dismissed(&t.db()).unwrap(), 1);
    assert_eq!(clear_dismissed(&t.db()).unwrap(), 1);
    assert_eq!(shown(&t, MAIL).1, 0);
}

/// 011 US4: the version before kept a dismissed `long_paragraph` with this category, rule,
/// sentence and words; more settings and new reasons do not bring it back.
#[test]
fn a_long_paragraph_dismissed_before_stays_hidden() {
    use offlinegloss_core::userdata::write_marks::Identity;
    let t = TestData::new();
    let long = "We left. ".repeat(6);
    let long = long.trim();
    let text = format!("Hi Anna,\n\n{long}\n\nCall me.\n\nBye,\nTom");
    let has = |v: &(Vec<String>, usize)| v.0.iter().any(|r| r == "long_paragraph");
    assert!(has(&shown(&t, &text)));
    let id = Identity {
        category: offlinegloss_core::write::Category::LongSentence,
        rule: "long_paragraph".into(),
        sentence: long.into(),
        words: long.into(),
    };
    dismiss(&t.db(), &id).unwrap();
    let after = shown(&t, &text);
    assert!(!has(&after) && after.1 == 1, "{after:?}");
}

#[test]
fn of_several_places_only_the_dismissed_one_goes() {
    let t = TestData::new();
    let text = "Hi Anna,\n\nWe left today! Ben came back!\n\nBye,\nTom";
    dismiss_in(&t, text, "exclamation");
    let mut f = found(text);
    let marks = Marks::load(&t.db()).unwrap();
    assert_eq!(hide(text, true, &mut f, &marks, false), 0);
    assert_eq!(rule(&f, "exclamation").places.len(), 1);
}

#[test]
fn marks_hold_no_text_and_differ_between_machines() {
    let (a, b) = (TestData::new(), TestData::new());
    let mark = |t: &TestData| -> Vec<u8> {
        dismiss_in(t, MAIL, "simpler_word");
        let db = t.db();
        let q = "SELECT mark FROM write_dismissed";
        db.conn().query_row(q, [], |r| r.get(0)).unwrap()
    };
    let (x, y) = (mark(&a), mark(&b));
    assert_eq!((x.len(), y.len()), (32, 32));
    assert_ne!(x, y);
    for f in std::fs::read_dir(a.paths.data_dir()).unwrap() {
        let p = f.unwrap().path();
        if p.is_file() {
            let bytes = std::fs::read(&p).unwrap();
            let has = |w: &str| bytes.windows(w.len()).any(|b| b == w.as_bytes());
            assert!(!has("utilize") && !has("contract"), "{}", p.display());
        }
    }
}

#[test]
fn words_are_added_listed_and_removed() {
    let t = TestData::new();
    let db = t.db();
    let w = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let list = || -> Vec<String> {
        own_words(&db)
            .unwrap()
            .into_iter()
            .map(|w| w.word)
            .collect()
    };
    assert_eq!(
        add_words(&db, &w(&["Kubelet", "e2e", " kubelet "])).unwrap(),
        2
    );
    assert_eq!(add_words(&db, &w(&["rock’n"])).unwrap(), 1);
    assert_eq!(list(), ["e2e", "kubelet", "rock'n"]);
    for bad in ["", "two words", "123", "a;b", &"x".repeat(61)] {
        assert!(add_words(&db, &w(&["fine", bad])).is_err(), "{bad}");
    }
    assert!(remove_words(&db, &w(&["e2e", "other"])).is_err());
    assert_eq!(list().len(), 3, "nothing added or removed by a bad call");
    remove_words(&db, &w(&["E2E", "rock’n"])).unwrap();
    assert_eq!(list(), ["kubelet"]);
}
