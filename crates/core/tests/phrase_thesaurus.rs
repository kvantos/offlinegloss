//! 009 T013: synonyms from the fixture thesaurus (spec US1; data-model.md §2; research R3).

use offlinegloss_core::dict::ogdict::DictKind;
use offlinegloss_core::dict::registry::{self, OpenDict, open_enabled_kind};
use offlinegloss_core::phrase::{
    self, Group, Kind, NO_THESAURUS, PhraseQuery, PhraseResult, Register, Source, THESAURUS_OFF,
    search_offline,
};
use offlinegloss_core::test_util::{TestData, install_phrase_fixtures};
use offlinegloss_core::userdata::db::UserDb;

fn data() -> TestData {
    let t = TestData::new();
    install_phrase_fixtures(&t.paths).unwrap();
    t
}

fn thesauri(t: &TestData) -> Vec<OpenDict> {
    open_enabled_kind(&t.db(), &t.paths, &[], DictKind::Thesaurus).unwrap()
}

fn search(t: &TestData, q: PhraseQuery) -> PhraseResult {
    search_offline(&q, &thesauri(t)).unwrap()
}

fn synonyms(r: &PhraseResult) -> Vec<&Group> {
    r.groups
        .iter()
        .filter(|g| g.kind == Kind::Synonym)
        .collect()
}

fn words(g: &Group) -> Vec<&str> {
    g.results.iter().map(|i| i.text.as_str()).collect()
}

#[test]
fn groups_by_sense_with_word_class_and_meaning() {
    let t = data();
    let r = search(&t, PhraseQuery::new("issue"));
    let g = synonyms(&r);
    assert_eq!(g[0].pos.as_deref(), Some("noun"));
    assert_eq!(
        g[0].meaning.as_deref(),
        Some("An important question that is in dispute and must be settled.")
    );
    assert_eq!(
        g[0].example.as_deref(),
        Some("The issue of the budget came up again.")
    );
    // The query word itself is never a result.
    assert_eq!(words(g[0]), ["matter", "subject", "topic"]);
    assert!(g.iter().any(|g| g.pos.as_deref() == Some("verb")
        && words(g) == ["publish", "bring out", "put out", "release"]));
    // A sense without other words is no group.
    assert!(g.iter().all(|g| !g.results.is_empty()));
    let i = &g[0].results[0];
    assert_eq!(
        (i.source, i.register, i.meaning.clone()),
        (Source::Thesaurus, Register::Unknown, None)
    );
    assert_eq!(r.base_form, None);
}

#[test]
fn at_most_five_senses_per_word_class_unless_all() {
    let t = data();
    let r = search(&t, PhraseQuery::new("issue"));
    let nouns = synonyms(&r)
        .iter()
        .filter(|g| g.pos.as_deref() == Some("noun"))
        .count();
    assert_eq!(nouns, 5);
    assert_eq!(r.hidden, 1);
    let mut q = PhraseQuery::new("issue");
    q.all = true;
    let r = search(&t, q);
    let nouns = synonyms(&r)
        .iter()
        .filter(|g| g.pos.as_deref() == Some("noun"))
        .count();
    assert_eq!((nouns, r.hidden), (6, 0));
}

#[test]
fn inflected_forms_give_the_base_form() {
    let t = data();
    let base = search(&t, PhraseQuery::new("issue"));
    for form in ["issues", "issued", "Issuing"] {
        let r = search(&t, PhraseQuery::new(form));
        assert_eq!(r.base_form.as_deref(), Some("issue"), "{form}");
        let verbs: Vec<_> = synonyms(&r)
            .into_iter()
            .filter(|g| g.pos.as_deref() == Some("verb"))
            .collect();
        assert_eq!(
            words(verbs[0]),
            ["publish", "bring out", "put out", "release"]
        );
    }
    // "issues" is a form of the noun and of the verb.
    assert_eq!(
        synonyms(&search(&t, PhraseQuery::new("issues"))).len(),
        synonyms(&base).len()
    );
}

#[test]
fn expressions_have_their_own_entry() {
    let t = data();
    let r = search(&t, PhraseQuery::new("look into"));
    let g = synonyms(&r);
    assert_eq!(g.len(), 1);
    assert_eq!(words(g[0]), ["investigate", "examine"]);
}

#[test]
fn informal_after_neutral_dated_and_offensive_only_with_all() {
    let t = data();
    let r = search(&t, PhraseQuery::new("idiot"));
    assert_eq!(words(synonyms(&r)[0]), ["fool", "dimwit"]);
    assert_eq!(synonyms(&r)[0].results[1].register, Register::Informal);
    assert_eq!(r.hidden, 2);

    let mut q = PhraseQuery::new("idiot");
    q.all = true;
    let r = search(&t, q);
    let g = synonyms(&r)[0];
    assert_eq!(words(g), ["fool", "dimwit", "nincompoop", "dolt"]);
    assert_eq!(g.results[2].labels, ["dated"]);
    assert_eq!(g.results[3].labels, ["offensive"]);

    let r = search(&t, PhraseQuery::new("help"));
    let verb = synonyms(&r)
        .into_iter()
        .find(|g| g.pos.as_deref() == Some("verb"))
        .unwrap();
    assert_eq!(words(verb), ["assist", "aid", "give a hand"]);
}

#[test]
fn unknown_word_and_no_thesaurus() {
    let t = data();
    let r = search(&t, PhraseQuery::new("kubelet"));
    assert!(synonyms(&r).is_empty());
    assert!(r.skipped.is_empty());

    let empty = TestData::new();
    let r = search_offline(&PhraseQuery::new("issue"), &[]).unwrap();
    assert!(synonyms(&r).is_empty());
    assert_eq!(r.skipped.len(), 1);
    assert_eq!(
        (r.skipped[0].check.as_str(), r.skipped[0].reason.as_str()),
        ("synonyms", NO_THESAURUS)
    );
    drop(empty);
}

/// Follow-up 1: installed, but switched off.
#[test]
fn a_switched_off_thesaurus_is_named() {
    let t = data();
    let db = UserDb::open(&t.paths.user_db()).unwrap();
    let reasons = |db: &UserDb| -> Vec<String> {
        let r = phrase::search_installed(&PhraseQuery::new("issue"), db, &t.paths).unwrap();
        r.skipped.into_iter().map(|s| s.reason).collect()
    };
    assert!(reasons(&db).is_empty());
    let id = thesauri(&t)[0].id.clone();
    registry::set_enabled(&db, &id, false).unwrap();
    assert_eq!(reasons(&db), [format!("{THESAURUS_OFF}{id}")]);
    registry::remove(&db, &t.paths, &id).unwrap();
    assert_eq!(reasons(&db), [NO_THESAURUS]);
}

#[test]
fn kinds_filter_and_query_errors() {
    let t = data();
    let mut q = PhraseQuery::new("issue");
    q.kinds = vec![Kind::Bank];
    assert!(synonyms(&search(&t, q)).is_empty());

    for bad in ["", "   ", "книга", "书", &"a".repeat(201)] {
        let e = search_offline(&PhraseQuery::new(bad), &thesauri(&t)).unwrap_err();
        assert_eq!(e.code(), "usage", "{bad:?}");
    }
    assert!(search_offline(&PhraseQuery::new("a".repeat(200)), &thesauri(&t)).is_ok());
}

/// US4 without a model: the word class from a cue before the word; no cue, every class; no
/// phrase bank (spec US4 scenario 3).
#[test]
fn a_sentence_picks_the_word_class() {
    let t = data();
    let pos_of = |sentence: &str| {
        let mut q = PhraseQuery::new("issue");
        q.sentence = Some(sentence.into());
        let r = search(&t, q);
        assert!(r.groups.iter().all(|g| g.kind == Kind::Synonym));
        let mut pos: Vec<String> = synonyms(&r).iter().filter_map(|g| g.pos.clone()).collect();
        pos.dedup();
        pos
    };
    assert_eq!(pos_of("We will issue a statement."), ["verb"]);
    assert_eq!(pos_of("This issue is new."), ["noun"]);
    assert_eq!(pos_of("Issue resolved."), ["noun", "verb"]);
}

/// A headword without synonyms that is also an inflected form: the base form is shown.
#[test]
fn a_headword_without_synonyms_falls_back_to_the_base_form() {
    let t = data();
    let r = search(&t, PhraseQuery::new("improved"));
    assert_eq!(r.base_form.as_deref(), Some("improve"));
    assert_eq!(words(synonyms(&r)[0]), ["better", "enhance"]);
}
