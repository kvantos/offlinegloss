//! 009 T023: the built-in phrase bank (spec US2; data-model.md §4; research R6).

use std::collections::HashSet;

use offlinegloss_core::phrase::bank::{self, How};
use offlinegloss_core::phrase::{Kind, PhraseQuery, Register, Source, search_offline};

const FUNCTIONS: [&str; 24] = [
    "adding",
    "comparing",
    "contrast",
    "cause",
    "result",
    "example",
    "sequence",
    "summary",
    "request",
    "apology",
    "appreciation",
    "wishes",
    "announcement",
    "reminder",
    "agreeing",
    "disagreeing",
    "opening",
    "introducing",
    "next-steps",
    "options",
    "recommending",
    "problem",
    "acknowledging",
    "absence",
];

#[test]
fn shipped_bank_is_complete() {
    let all = bank::all();
    let ids: HashSet<&str> = all.iter().map(|f| f.id.as_str()).collect();
    assert_eq!(ids.len(), all.len(), "ids are unique");
    for id in FUNCTIONS {
        assert!(ids.contains(id), "missing function {id}");
    }
    let mut names = HashSet::new();
    for f in all {
        assert!(
            !f.name.trim().is_empty() && !f.description.trim().is_empty(),
            "{}",
            f.id
        );
        assert!(
            f.phrases.len() >= 4,
            "{} has {} phrases",
            f.id,
            f.phrases.len()
        );
        for a in f.aliases.iter().chain([&f.id]) {
            assert!(names.insert(a.to_lowercase()), "name {a} used twice");
        }
        for p in &f.phrases {
            assert!(
                !p.text.trim().is_empty() && !p.meaning.trim().is_empty(),
                "{}",
                f.id
            );
            assert!(!p.example.trim().is_empty(), "{}: {}", f.id, p.text);
            assert_ne!(p.register, Register::Unknown, "{}: {}", f.id, p.text);
            assert_eq!(p.level.is_some(), f.id == "request", "{}: {}", f.id, p.text);
        }
    }
    let req = all.iter().find(|f| f.id == "request").unwrap();
    let levels: Vec<u8> = req.phrases.iter().map(|p| p.level.unwrap()).collect();
    assert!(levels.windows(2).all(|w| w[0] <= w[1]), "{levels:?}");
    assert_eq!((levels[0], *levels.last().unwrap()), (1, 4));
    assert!((1..=4).all(|l| levels.contains(&l)));
}

/// The rules of the maintainer's notes (009 T029), which hold for the whole bank.
#[test]
fn the_bank_follows_the_writing_rules() {
    for f in bank::all() {
        for p in &f.phrases {
            let text = format!("{} {}", p.text, p.example).to_lowercase();
            let has = |w: &str| {
                text.split(|c: char| !c.is_alphanumeric() && c != '\'')
                    .any(|x| x == w)
            };
            assert!(!text.contains('!'), "{}: {}", f.id, p.text);
            for w in ["must", "should", "really"] {
                assert!(!has(w), "{}: {} has \"{w}\"", f.id, p.text);
            }
            assert!(
                !has("just") || p.text.starts_with("just as"),
                "{}: {}",
                f.id,
                p.text
            );
            let short = ["n't", "'ll", "'m", "'re", "'ve", "'d", "let's", "it's"]
                .iter()
                .any(|c| text.contains(c));
            assert!(
                !short || p.register == Register::Informal,
                "{}: \"{}\" has a short form",
                f.id,
                p.text
            );
        }
    }
}

fn matched(q: &str) -> Vec<(String, How)> {
    bank::find(q)
        .into_iter()
        .map(|(f, h)| (f.id.clone(), h))
        .collect()
}

#[test]
fn matching_by_id_alias_phrase_and_distance() {
    assert_eq!(matched("request"), [("request".to_owned(), How::Id)]);
    assert_eq!(matched("  Request "), [("request".to_owned(), How::Id)]);
    assert_eq!(matched("thanks"), [("appreciation".to_owned(), How::Alias)]);
    assert!(matched("however").contains(&("contrast".to_owned(), How::Phrase)));
    assert_eq!(
        matched("contrasting"),
        [("contrast".to_owned(), How::Close)]
    );
    assert_eq!(matched("apologgy"), [("apology".to_owned(), How::Close)]);
    assert_eq!(
        matched("appreciaton"),
        [("appreciation".to_owned(), How::Close)]
    );
    // The functions added after 009.
    for (q, id) in [
        ("introduce", "introducing"),
        ("out-of-office", "absence"),
        ("next step", "next-steps"),
        ("next steps", "next-steps"),
        ("suggestion", "options"),
        ("recommend", "recommending"),
    ] {
        assert_eq!(matched(q)[0].0, id, "{q}");
    }
    // Short queries are not matched by distance; nothing for unrelated words.
    assert!(matched("qzx").is_empty());
    assert!(matched("kubelet").is_empty());
    // Two edits from a short name are not close: "least" is not "please" (request).
    assert!(matched("least").is_empty());
    assert!(matched("requst").contains(&("request".to_owned(), How::Close)));
}

#[test]
fn bank_groups_in_offline_search() {
    let r = search_offline(&PhraseQuery::new("request"), &[]).unwrap();
    let g = r.groups.iter().find(|g| g.kind == Kind::Bank).unwrap();
    assert_eq!(g.function.as_ref().unwrap().id, "request");
    assert!(g.meaning.is_some());
    assert!(
        g.results
            .iter()
            .all(|i| i.source == Source::PhraseBank && i.example.is_some())
    );
    assert_eq!(g.results[0].level, Some(1));

    let mut q = PhraseQuery::new("request");
    q.register = Some(Register::Formal);
    let r = search_offline(&q, &[]).unwrap();
    assert!(
        r.groups
            .iter()
            .flat_map(|g| &g.results)
            .all(|i| i.register == Register::Formal)
    );

    let mut q = PhraseQuery::new("request");
    q.kinds = vec![Kind::Synonym];
    assert!(search_offline(&q, &[]).unwrap().groups.is_empty());

    let functions = bank::functions();
    assert_eq!(functions.len(), bank::all().len());
    assert!(functions.iter().all(|f| f.phrases >= 4));
}
