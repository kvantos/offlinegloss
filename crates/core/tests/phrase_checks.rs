//! 009 T031: checks on model answers and confirmation (data-model.md §2 checks 1–6; research
//! R4, R5), on the fixture idiom dictionary and the answers recorded in the spike.

use offlinegloss_core::dict::registry::{self, OpenDict};
use offlinegloss_core::phrase::checks::{self, NO_ENGLISH_DICTIONARY, Raw};
use offlinegloss_core::phrase::{Group, Kind, PhraseItem, PhraseQuery, Register};
use offlinegloss_core::test_util::{TestData, install_phrase_fixtures};
use offlinegloss_core::userdata::db::UserDb;

fn dicts() -> (TestData, Vec<OpenDict>) {
    let t = TestData::new();
    install_phrase_fixtures(&t.paths).unwrap();
    let db = UserDb::open(&t.paths.user_db()).unwrap();
    let d = registry::open_enabled(&db, &t.paths, &[]).unwrap();
    (t, d)
}

fn raw(kind: Kind, text: &str, register: Register) -> Raw {
    Raw {
        kind,
        text: text.into(),
        meaning: Some("a meaning".into()),
        register,
        example: Some(format!("An example with {text}.")),
    }
}

fn all(groups: &[Group]) -> Vec<(Kind, &PhraseItem)> {
    groups
        .iter()
        .flat_map(|g| g.results.iter().map(move |i| (g.kind, i)))
        .collect()
}

fn find<'a>(groups: &'a [Group], text: &str) -> Option<(Kind, &'a PhraseItem)> {
    all(groups).into_iter().find(|(_, i)| i.text == text)
}

#[test]
fn duplicates_the_query_and_incomplete_results_are_dropped() {
    let (_t, d) = dicts();
    let q = PhraseQuery::new("start over");
    let mut no_meaning = raw(Kind::Phrasing, "begin anew", Register::Neutral);
    no_meaning.meaning = None;
    let mut no_example = raw(Kind::Phrasing, "restart", Register::Neutral);
    no_example.example = Some("  ".into());
    let c = checks::check_ideas(
        &q,
        vec![
            raw(Kind::Phrasing, "Start over", Register::Neutral),
            raw(Kind::Phrasing, "begin again", Register::Neutral),
            raw(Kind::Phrasing, "Begin  again.", Register::Neutral),
            no_meaning,
            no_example,
        ],
        &d,
    )
    .unwrap();
    let texts: Vec<_> = all(&c.groups).iter().map(|(_, i)| i.text.clone()).collect();
    assert_eq!(texts, ["begin again"]);
    assert_eq!(c.dropped, 4);
}

#[test]
fn phrasal_verbs_of_the_wrong_shape_are_relabelled() {
    let (_t, d) = dicts();
    let c = checks::check_ideas(
        &PhraseQuery::new("start again"),
        vec![
            raw(Kind::PhrasalVerb, "start over", Register::Neutral),
            raw(Kind::PhrasalVerb, "put something off", Register::Neutral),
            raw(Kind::PhrasalVerb, "reboot", Register::Neutral),
            raw(
                Kind::PhrasalVerb,
                "go back to the drawing board",
                Register::Neutral,
            ),
            raw(Kind::PhrasalVerb, "turn down an offer", Register::Neutral),
            raw(Kind::PhrasalVerb, "make a fresh start", Register::Neutral),
        ],
        &d,
    )
    .unwrap();
    let kind = |t: &str| find(&c.groups, t).unwrap().0;
    assert_eq!(kind("start over"), Kind::PhrasalVerb);
    assert_eq!(kind("put something off"), Kind::PhrasalVerb);
    assert_eq!(kind("reboot"), Kind::Phrasing);
    assert_eq!(kind("go back to the drawing board"), Kind::Idiom);
    assert_eq!(kind("make a fresh start"), Kind::Phrasing);
    let (k, offer) = find(&c.groups, "turn down an offer").unwrap();
    assert_eq!((k, offer.confirmed), (Kind::PhrasalVerb, Some(true)));
    // Relabelled phrasings are not looked up; a relabelled idiom is.
    assert_eq!(find(&c.groups, "reboot").unwrap().1.confirmed, None);
    assert_eq!(
        find(&c.groups, "go back to the drawing board")
            .unwrap()
            .1
            .confirmed,
        Some(true)
    );
}

#[test]
fn confirmation_with_possessives_objects_and_shorter_runs() {
    let (_t, d) = dicts();
    // One idiom per answer: at most three are kept of one kind.
    let confirmed = |t: &str| {
        let c = checks::check_ideas(
            &PhraseQuery::new("work hard"),
            vec![raw(Kind::Idiom, t, Register::Neutral)],
            &d,
        )
        .unwrap();
        assert!(c.skipped.is_empty());
        find(&c.groups, t).unwrap().1.confirmed
    };
    assert_eq!(confirmed("work my fingers to the bone"), Some(true));
    assert_eq!(confirmed("start from scratch"), Some(true));
    assert_eq!(confirmed("keep an eye on it"), Some(true));
    assert_eq!(confirmed("see eye to eye."), Some(true));
    // Not in the dictionary: kept and marked.
    assert_eq!(confirmed("burn the midnight oil"), Some(false));
    // Function words alone ("of the") do not confirm.
    assert_eq!(confirmed("in the end of the day"), Some(false));
    // A one-word entry says nothing about an idiom.
    assert_eq!(confirmed("swamped"), Some(false));
    assert_eq!(confirmed("be swamped"), Some(false));
}

#[test]
fn sayings_need_the_whole_expression() {
    let (_t, d) = dicts();
    let c = checks::check_ideas(
        &PhraseQuery::new("work hard"),
        vec![
            raw(Kind::Saying, "No pain, no gain.", Register::Neutral),
            raw(
                Kind::Saying,
                "Hard work pays off in the end.",
                Register::Neutral,
            ),
            raw(
                Kind::Saying,
                "You have to see eye to eye with luck.",
                Register::Neutral,
            ),
            // Entries, but no proverbs.
            raw(Kind::Saying, "Busy as a bee", Register::Neutral),
            raw(Kind::Saying, "Start afresh.", Register::Neutral),
        ],
        &d,
    )
    .unwrap();
    let texts: Vec<_> = all(&c.groups).iter().map(|(_, i)| i.text.clone()).collect();
    assert_eq!(texts, ["No pain, no gain."]);
    assert_eq!(
        find(&c.groups, "No pain, no gain.").unwrap().1.confirmed,
        Some(true)
    );
}

#[test]
fn dictionary_register_wins_and_the_filter_applies() {
    let (_t, d) = dicts();
    let ideas = || {
        vec![
            raw(Kind::PhrasalVerb, "slip up", Register::Formal),
            raw(Kind::PhrasalVerb, "mess up", Register::Neutral),
            raw(Kind::Phrasing, "make an error", Register::Formal),
            raw(Kind::PhrasalVerb, "deal with", Register::Informal),
        ]
    };
    let c = checks::check_ideas(&PhraseQuery::new("err"), ideas(), &d).unwrap();
    let reg = |t: &str| find(&c.groups, t).unwrap().1.register;
    assert_eq!(reg("slip up"), Register::Informal);
    assert_eq!(reg("mess up"), Register::Informal);
    // The dictionary has no mark: the model's stays.
    assert_eq!(reg("deal with"), Register::Informal);

    let mut q = PhraseQuery::new("err");
    q.register = Some(Register::Formal);
    let c = checks::check_ideas(&q, ideas(), &d).unwrap();
    let texts: Vec<_> = all(&c.groups).iter().map(|(_, i)| i.text.clone()).collect();
    assert_eq!(texts, ["make an error"]);
}

#[test]
fn nothing_is_confirmed_without_an_english_dictionary() {
    let c = checks::check_ideas(
        &PhraseQuery::new("work hard"),
        vec![
            raw(Kind::Idiom, "see eye to eye", Register::Neutral),
            raw(Kind::Saying, "No pain, no gain.", Register::Neutral),
            raw(Kind::Phrasing, "work a lot", Register::Neutral),
        ],
        &[],
    )
    .unwrap();
    assert_eq!(
        find(&c.groups, "see eye to eye").unwrap().1.confirmed,
        Some(false)
    );
    assert!(find(&c.groups, "No pain, no gain.").is_none());
    assert_eq!(find(&c.groups, "work a lot").unwrap().1.confirmed, None);
    assert_eq!(c.skipped.len(), 1);
    assert_eq!(c.skipped[0].reason, NO_ENGLISH_DICTIONARY);
}

#[test]
fn groups_follow_the_kind_order_with_at_most_three() {
    let (_t, d) = dicts();
    let mut list = vec![raw(Kind::Idiom, "see eye to eye", Register::Neutral)];
    for t in ["a b", "c d", "e f", "g h"] {
        list.push(raw(Kind::Phrasing, t, Register::Neutral));
    }
    let c = checks::check_ideas(&PhraseQuery::new("agree"), list, &d).unwrap();
    let kinds: Vec<_> = c.groups.iter().map(|g| g.kind).collect();
    assert_eq!(kinds, [Kind::Phrasing, Kind::Idiom]);
    assert_eq!(c.groups[0].results.len(), 3);
    assert!(
        c.groups
            .iter()
            .all(|g| g.meaning.is_none() && g.pos.is_none())
    );
}

/// Every recorded spike answer can be read and checked; no saying survives that the
/// fixture dictionary does not list, and no result repeats the idea.
#[test]
fn spike_answers() {
    let (_t, d) = dicts();
    for file in ["answers-e2b-v1.jsonl", "answers-e2b-v2.jsonl"] {
        let path = format!(
            "{}/tests/fixtures/phrase/{file}",
            env!("CARGO_MANIFEST_DIR")
        );
        let text = std::fs::read_to_string(path).unwrap();
        let mut ideas = 0;
        for line in text.lines() {
            let v: serde_json::Value = serde_json::from_str(line).unwrap();
            if v["type"] != "idea" {
                continue;
            }
            ideas += 1;
            let q = v["q"].as_str().unwrap();
            let raw = checks::parse_ideas(v["answer"].as_str().unwrap())
                .unwrap_or_else(|| panic!("{file}: unreadable answer for {q}"));
            assert!(!raw.is_empty(), "{q}");
            let c = checks::check_ideas(&PhraseQuery::new(q), raw, &d).unwrap();
            for (kind, i) in all(&c.groups) {
                assert!(!i.text.eq_ignore_ascii_case(q), "{q}");
                assert!(
                    i.meaning.is_some() && i.example.is_some(),
                    "{q}: {}",
                    i.text
                );
                if kind == Kind::Saying {
                    assert_eq!(i.confirmed, Some(true), "{q}: {}", i.text);
                }
                if kind == Kind::PhrasalVerb {
                    assert!(i.text.contains(' '), "{q}: {}", i.text);
                }
            }
        }
        assert!(ideas >= 12, "{file}: {ideas}");
    }
}
