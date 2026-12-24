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

/// Follow-up 2: the query with words added is not another way to say it, but an idiom of its
/// own that contains the query is.
#[test]
fn the_query_padded_out_is_dropped() {
    let (_t, d) = dicts();
    let check = |q: &str, list: Vec<Raw>| {
        let c = checks::check_ideas(&PhraseQuery::new(q), list, &d).unwrap();
        let texts: Vec<_> = all(&c.groups).iter().map(|(_, i)| i.text.clone()).collect();
        (texts, c.dropped_by.get("padded").copied().unwrap_or(0))
    };
    let n = Register::Neutral;
    let (texts, padded) = check(
        "look into",
        vec![
            raw(Kind::PhrasalVerb, "look into something", n),
            raw(Kind::Idiom, "Look into the matter.", n),
            raw(Kind::Phrasing, "look into the details", n),
            raw(Kind::Phrasing, "examine closely", n),
        ],
    );
    assert_eq!((texts, padded), (vec!["examine closely".to_owned()], 3));
    let (texts, padded) = check(
        "go back",
        vec![
            raw(Kind::Idiom, "go back to the drawing board", n),
            raw(Kind::Idiom, "go back to the start", n),
        ],
    );
    assert_eq!(texts, ["go back to the drawing board"]);
    assert_eq!(padded, 1);
    // One word: many real expressions contain it.
    let (texts, padded) = check(
        "work",
        vec![raw(Kind::Idiom, "work my fingers to the bone", n)],
    );
    assert_eq!((texts.len(), padded), (1, 0));
}

/// Follow-up 3: other current meanings of an expression the dictionary lists.
#[test]
fn further_meanings_are_named() {
    let (_t, d) = dicts();
    let also = |text: &str, meaning: &str| {
        let mut r = raw(Kind::PhrasalVerb, text, Register::Neutral);
        r.meaning = Some(meaning.into());
        let c = checks::check_ideas(&PhraseQuery::new("get"), vec![r], &d).unwrap();
        find(&c.groups, text).unwrap().1.also.clone()
    };
    let remove = "to remove something and put it in a different place";
    let subtract = "to subtract or diminish something";
    let learn = "to learn or understand the main point of an event";
    // The meaning the model gave is left out, and so is the obsolete one.
    assert_eq!(
        also("take away", "learn the main point from something"),
        [remove, subtract]
    );
    assert_eq!(also("take away", "remove from a place"), [subtract, learn]);
    // At most two, also when no listed meaning is close to the given one.
    assert_eq!(also("take away", "steal"), [remove, subtract]);
    // One meaning, or not listed.
    assert!(also("put off", "delay").is_empty());
    assert!(also("back out", "withdraw").is_empty());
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

// ---- US4: replacements in a sentence (data-model.md §2 checks 1–4, §5; FR-014) ----

fn replacement(text: &str, register: Register, sentence: &str) -> checks::RawReplacement {
    checks::RawReplacement {
        text: text.into(),
        register,
        sentence: Some(sentence.into()),
    }
}

fn in_sentence(word: &str, sentence: &str) -> PhraseQuery {
    let mut q = PhraseQuery::new(word);
    q.sentence = Some(sentence.into());
    q
}

fn kept(c: &checks::Checked) -> Vec<(&str, &str)> {
    all(&c.groups)
        .into_iter()
        .map(|(k, i)| {
            assert_eq!(k, Kind::Phrasing);
            (i.text.as_str(), i.sentence.as_deref().unwrap())
        })
        .collect()
}

/// The answers of Gemma 4 E2B recorded in the spike (answers-e2b-v1.jsonl).
#[test]
fn a_change_outside_the_marked_word_is_dropped() {
    let q = in_sentence("help", "Can you help me understand the report?");
    let raw = checks::parse_replacements(
        r#"{"results":[{"text":"assist","register":"formal","sentence":"Can you assist me understand the report?"},{"text":"aid","register":"neutral","sentence":"Can you aid me understand the report?"},{"text":"clarify","register":"neutral","sentence":"Can you clarify the report for me?"},{"text":"explain","register":"neutral","sentence":"Can you explain the report to me?"},{"text":"guide","register":"neutral","sentence":"Can you guide me through the report?"}]}"#,
    )
    .unwrap();
    let c = checks::check_replacements(&q, raw);
    let texts: Vec<_> = kept(&c).iter().map(|(t, _)| *t).collect();
    assert_eq!(texts, ["assist", "aid"]);
    assert_eq!(c.dropped_by.get("changed_sentence"), Some(&3));

    let q = in_sentence("address", "We need to address the billing problem.");
    let c = checks::check_replacements(
        &q,
        vec![
            replacement(
                "deal with",
                Register::Neutral,
                "We need to deal with the billing problem.",
            ),
            // The text does not match what stands in the sentence.
            replacement(
                "tackle",
                Register::Neutral,
                "We need to handle the billing problem.",
            ),
            // Something else changed too.
            replacement("fix", Register::Neutral, "We must fix the billing problem."),
            replacement(
                "solve",
                Register::Neutral,
                "We need to solve the billing issue.",
            ),
            replacement(
                "resolve",
                Register::Formal,
                "We need to resolve the billing problem",
            ),
        ],
    );
    assert_eq!(
        kept(&c),
        [("deal with", "We need to deal with the billing problem.")]
    );
    assert_eq!(c.dropped, 4);
}

#[test]
fn spaces_quotes_and_case_are_normalized() {
    let q = in_sentence("address", "Let’s  address the “billing” problem.");
    let c = checks::check_replacements(
        &q,
        vec![
            replacement(
                "tackle",
                Register::Neutral,
                "Let's tackle the \"billing\" problem.",
            ),
            replacement(
                "handle",
                Register::Neutral,
                "  Let’s handle   the “billing” problem.  ",
            ),
        ],
    );
    assert_eq!(kept(&c).len(), 2, "{c:?}");
    // A marked word at the start may be capitalized.
    let q = in_sentence("check", "Check the figures.");
    let c = checks::check_replacements(
        &q,
        vec![replacement(
            "review",
            Register::Neutral,
            "Review the figures.",
        )],
    );
    assert_eq!(kept(&c), [("review", "Review the figures.")]);
}

#[test]
fn repeats_the_word_itself_and_missing_sentences_are_dropped() {
    let q = in_sentence("issues", "Any issues with it?");
    let mut no_sentence = replacement("concerns", Register::Neutral, "");
    no_sentence.sentence = None;
    let c = checks::check_replacements(
        &q,
        vec![
            replacement("Issues", Register::Neutral, "Any Issues with it?"),
            replacement("problems", Register::Neutral, "Any problems with it?"),
            replacement("Problems", Register::Neutral, "Any Problems with it?"),
            no_sentence,
        ],
    );
    assert_eq!(kept(&c), [("problems", "Any problems with it?")]);
    assert_eq!(c.dropped_by.get("repeat"), Some(&2));
    assert_eq!(c.dropped_by.get("incomplete"), Some(&1));
}

#[test]
fn at_most_eight_and_the_register_asked_for() {
    let words = [
        "fix", "solve", "handle", "tackle", "resolve", "settle", "sort", "mend", "repair", "cure",
    ];
    let raw: Vec<_> = words
        .iter()
        .map(|w| replacement(w, Register::Neutral, &format!("We {w} it.")))
        .collect();
    let q = in_sentence("address", "We address it.");
    let c = checks::check_replacements(&q, raw);
    assert_eq!(kept(&c).len(), checks::MAX_REPLACEMENTS);
    assert_eq!(c.dropped_by.get("cap"), Some(&2));

    let mut q = in_sentence("address", "We address it.");
    q.register = Some(Register::Formal);
    let c = checks::check_replacements(
        &q,
        vec![
            replacement("sort out", Register::Informal, "We sort out it."),
            replacement("resolve", Register::Formal, "We resolve it."),
            replacement("fix", Register::Unknown, "We fix it."),
        ],
    );
    let texts: Vec<_> = kept(&c).iter().map(|(t, _)| *t).collect();
    assert_eq!(texts, ["resolve", "fix"]);
}

#[test]
fn the_word_must_be_in_a_sentence_of_at_most_500_characters() {
    let code = |q: &PhraseQuery| match q.validate() {
        Err(offlinegloss_core::CoreError::InvalidInput(_)) => "invalid_input",
        other => panic!("{other:?}"),
    };
    let q = in_sentence("address", "We fix it.");
    assert_eq!(code(&q), "invalid_input");
    // Whole words only.
    let q = in_sentence("add", "We address it.");
    assert_eq!(code(&q), "invalid_input");
    let long = format!("We address it {}.", "and more ".repeat(60));
    assert!(long.chars().count() > 500);
    let q = in_sentence("address", &long);
    assert_eq!(code(&q), "invalid_input");
    in_sentence("Address", "address it now.")
        .validate()
        .unwrap();
}

#[test]
fn unreadable_replacements() {
    assert!(checks::parse_replacements("no json").is_none());
    let r = checks::parse_replacements(r#"{"results":[{"text":" ","register":"formal","sentence":"x"},{"text":"fix","register":"odd","sentence":"We fix it."}]}"#).unwrap();
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].register, Register::Unknown);
}
