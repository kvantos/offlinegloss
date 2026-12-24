//! 009 T043: the phrase evaluation set is well formed (data-model.md §6; research R9).

use offlinegloss_core::phrase::eval::{Set, eval_set};
use offlinegloss_core::phrase::{PhraseQuery, find_words};

#[test]
fn counts_and_held_out_items() {
    let set = eval_set();
    assert_eq!(set.version, 1);
    assert_eq!(set.words.len(), 30);
    // One inflected form per three words.
    assert_eq!(set.words.iter().filter(|w| w.form.is_some()).count(), 10);
    assert_eq!(set.ideas.len(), 20);
    let ideas_held = set.ideas.iter().filter(|i| i.set == Set::HeldOut).count();
    assert_eq!(ideas_held, 8);
    // The 12 ideas of spike round 1 come first and are for tuning.
    assert!(set.ideas[..12].iter().all(|i| i.set == Set::Dev));
    assert_eq!(set.sentences.len(), 10);
    let sentences_held = set
        .sentences
        .iter()
        .filter(|s| s.set == Set::HeldOut)
        .count();
    assert_eq!(sentences_held, 4);
}

#[test]
fn every_item_is_a_valid_query() {
    let set = eval_set();
    for w in &set.words {
        PhraseQuery::new(w.form.clone().unwrap_or_else(|| w.word.clone()))
            .validate()
            .unwrap();
    }
    for i in &set.ideas {
        PhraseQuery::new(i.idea.clone()).validate().unwrap();
    }
    for s in &set.sentences {
        assert!(find_words(&s.sentence, &s.word).is_some(), "{s:?}");
        let mut q = PhraseQuery::new(s.word.clone());
        q.sentence = Some(s.sentence.clone());
        q.validate().unwrap();
    }
    let mut words: Vec<&str> = set.words.iter().map(|w| w.word.as_str()).collect();
    words.sort_unstable();
    words.dedup();
    assert_eq!(words.len(), 30, "a word twice");
}
