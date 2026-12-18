//! 008 T012: spelling against a small English–English dictionary (research R3).

use offlinegloss_core::dict::ogdict::KeySpec;
use offlinegloss_core::dict::{Entry, Sense};
use offlinegloss_core::test_util::{TestData, entry, install_dict, sense, test_meta};
use offlinegloss_core::userdata::write_marks;
use offlinegloss_core::write::{
    CheckRequest, CheckResult, Finding, Priority, Speller, WriteSettings, check_rules,
};

fn data() -> TestData {
    let t = TestData::new();
    let e = |hw: &str, forms: &[&str]| -> (Entry, Vec<KeySpec>) {
        (
            entry(hw, &[], None, "noun", vec![sense("A meaning.", None)]),
            forms.iter().map(|f| KeySpec::form(*f, None)).collect(),
        )
    };
    let wrong = |hw: &str, gloss: &str, tag: Option<&str>| {
        let s = Sense {
            tags: tag.iter().map(|t| t.to_string()).collect(),
            ..sense(gloss, None)
        };
        (entry(hw, &[], None, "verb", vec![s]), vec![])
    };
    let mut entries: Vec<_> = [
        "the", "we", "a", "is", "and", "in", "it", "team", "clean", "up", "day", "word", "by",
    ]
    .iter()
    .map(|w| e(w, &[]))
    .collect();
    entries.push(e("report", &["reports", "reported"]));
    entries.push(e("send", &["sent"]));
    // Listed as a word, but only as a misspelling.
    entries.push(wrong("concensus", "Misspelling of consensus.", None));
    entries.push(wrong(
        "supercede",
        "Common misspelling",
        Some("misspelling"),
    ));
    // A surname does not make the lowercase word right.
    entries.push(e("Zorp", &[]));
    // Another sense is a real word.
    let mut two = wrong("ther", "Misspelling of there.", None);
    if let offlinegloss_core::dict::EntryBody::Structured { senses, .. } = &mut two.0.body {
        senses.push(sense("A rare animal.", None));
    }
    entries.push(two);
    install_dict(&t.paths, test_meta("en", "English", "en", "en"), &entries).unwrap();
    t
}

fn speller(t: &TestData) -> Speller {
    Speller::open(&t.db(), &t.paths).unwrap()
}

fn check(text: &str, s: &Speller) -> CheckResult {
    check_rules(&CheckRequest::new(text), &WriteSettings::default(), s).unwrap()
}

fn spelling(text: &str) -> Vec<Finding> {
    let t = data();
    let r = check(text, &speller(&t));
    assert!(r.summary.skipped.is_empty());
    r.findings
        .into_iter()
        .filter(|f| f.category.as_str() == "spelling")
        .collect()
}

#[test]
fn known_misspellings_have_the_right_word() {
    let f = spelling("We recieve the report. Teh team is in. The concensus is a word.");
    let got: Vec<_> = f
        .iter()
        .map(|f| (f.places[0].quote.as_str(), f.suggestions.clone()))
        .collect();
    assert_eq!(
        got,
        [
            ("recieve", vec!["receive".to_owned()]),
            ("Teh", vec!["The".to_owned()]),
            ("concensus", vec!["consensus".to_owned()]),
        ]
    );
    assert!(
        f.iter()
            .all(|f| f.priority == Priority::High && f.rule == "misspelling")
    );
    // Tagged as a misspelling, but the right word is not named.
    let f = spelling("We supercede the report.");
    assert_eq!((f.len(), f[0].suggestions.len()), (1, 0));
}

#[test]
fn right_words_forms_and_rare_senses() {
    assert!(spelling("The team reported it and sent the reports. The ther is in.").is_empty());
    assert!(spelling("The team's clean-up day. The team’s report.").is_empty());
}

#[test]
fn unknown_words_once_with_all_places() {
    let f = spelling("The kubelet is in the report. We report the kubelet. Zorp is in.");
    assert_eq!(f.len(), 1, "{f:#?}");
    assert_eq!(f[0].rule, "unknown_word");
    assert_eq!(f[0].places.len(), 2);
    // The capitalized one may be a name; only the other place is reported.
    let f = spelling("The GUI is in the gui report.");
    assert_eq!(f.len(), 1);
    assert_eq!(f[0].places.len(), 1);
    assert_eq!(f[0].places[0].quote, "gui");
}

#[test]
fn names_quotes_and_other_scripts_are_not_reported() {
    assert!(spelling("We report Kowalczyk and the “zeitgeist” in the word книга.").is_empty());
    assert!(spelling("The report is in `kubelet` and kubelet.conf.").is_empty());
    assert!(spelling("The shouldn't've is in.").is_empty());
}

#[test]
fn own_words_are_respected() {
    let t = data();
    write_marks::add_words(&t.db(), &["Kubelet".to_owned()]).unwrap();
    let s = speller(&t);
    assert!(
        check("The kubelet is in the kubelet-report.", &s)
            .findings
            .is_empty()
    );
}

#[test]
fn skipped_without_an_english_dictionary() {
    let t = TestData::new();
    offlinegloss_core::test_util::fixture_zh_en(&t.paths).unwrap();
    let r = check("We recieve the report.", &speller(&t));
    assert!(r.findings.is_empty());
    assert_eq!(r.summary.skipped.len(), 1);
    assert_eq!(r.summary.skipped[0].check, "spelling");
    assert!(r.summary.skipped[0].reason.contains("English–English"));
}

// 009 T006: a thesaurus alone does not make spelling run, and its words do not count as
// known (specs/009-phrase-finder data-model.md §3 Meta.kind).
#[test]
fn spelling_ignores_thesauri() {
    let t = TestData::new();
    offlinegloss_core::test_util::fixture_thesaurus_en(&t.paths).unwrap();
    let r = check("The issue is here.", &speller(&t));
    assert_eq!(r.summary.skipped.len(), 1, "{:?}", r.summary.skipped);
    assert_eq!(r.summary.skipped[0].check, "spelling");
}
