//! 011: `text structure`, `text repair` and `text breaks` (specs/011-text-structure contracts/cli.md),
//! without a model.

mod common;

use common::Env;

const TEXT: &str = "# Response times\n\nIn 2026 we received 18,400 requests, 22 % more than in the year before that.\n\n\
    The busiest month was October. We were tired.\n\n# Billing system\n\n- Invoices are sent on the first.\n- They are paid later.\n\n> Said by someone.\n";

fn file(env: &Env, name: &str, content: &str) -> String {
    let p = env.t.dir.path().join(name);
    std::fs::write(&p, content).unwrap();
    p.to_str().unwrap().to_owned()
}

#[test]
fn the_list_has_numbers_sizes_and_first_words() {
    let env = Env::new();
    let (code, out, err) = env.run(&["text", "structure", "--file", &file(&env, "r.md", TEXT)]);
    assert_eq!(code, 0, "{err}");
    insta::assert_snapshot!(out);
    // The same from an argument and from standard input.
    assert_eq!(env.run(&["text", "structure", TEXT]).1, out);
    assert_eq!(env.run_with_stdin(&["text", "structure"], TEXT).1, out);
}

#[test]
fn without_headings_and_in_other_languages() {
    let env = Env::new();
    let (_, out, _) = env.run(&["text", "structure", "We met there.\n\nIt was good."]);
    assert!(
        out.ends_with("2 paragraphs · 0 headings · English\n"),
        "{out}"
    );
    let (_, out, _) = env.run(&["text", "structure", "Мы встретились там.\n\nБыло хорошо."]);
    assert!(
        out.contains("Мы встретились там.") && out.contains("Russian"),
        "{out}"
    );
    let (_, out, _) = env.run(&["text", "structure", "照相机很好。\n\n我们喜欢它。"]);
    assert!(out.contains("2 paragraphs · 0 headings · Chinese"), "{out}");
}

#[test]
fn json_has_every_field_of_the_contract() {
    let env = Env::new();
    let (code, v) = env.json(&["text", "structure", TEXT]);
    assert_eq!(code, 0);
    assert_eq!(v["chars"].as_u64().unwrap() as usize, TEXT.chars().count());
    assert_eq!(v["lang"], "en");
    let p = v["paragraphs"].as_array().unwrap();
    assert_eq!(p.len(), 4);
    let keys: Vec<_> = p[0].as_object().unwrap().keys().collect();
    assert_eq!(keys.len(), 10, "{keys:?}");
    let chars: Vec<char> = TEXT.chars().collect();
    let (a, b) = (
        p[1]["start"].as_u64().unwrap(),
        p[1]["end"].as_u64().unwrap(),
    );
    let quote: String = chars[a as usize..b as usize].iter().collect();
    assert_eq!(quote, "The busiest month was October. We were tired.");
    assert_eq!(
        (p[1]["sentences"].as_u64(), &p[2]["kind"]),
        (Some(2), &"list".into())
    );
    assert_eq!(p[2]["heading"], "Billing system");
    assert_eq!(v["headings"][1]["text"], "Billing system");
    assert!(v["headings"][1]["end"].as_u64() > v["headings"][1]["start"].as_u64());
}

#[test]
fn org_files_by_their_name_or_by_choice() {
    let env = Env::new();
    let org = "* Costs\n:PROPERTIES:\n:ID: 1\n:END:\nWe paid more for the servers.\n\n#+begin_src sh\nls\n#+end_src\n\nIt was fine.\n";
    let f = file(&env, "r.org", org);
    let (_, by_name, _) = env.run(&["text", "structure", "--file", &f]);
    assert!(by_name.starts_with("Costs\n"), "{by_name}");
    assert!(by_name.contains("2 paragraphs · 1 heading"), "{by_name}");
    let chosen = env.run(&["text", "structure", "--format", "org", org]).1;
    assert_eq!(chosen, by_name);
    let (_, md, _) = env.run(&["text", "structure", "--file", &f, "--format", "markdown"]);
    assert!(!md.contains("1 heading ·"), "{md}");
}

#[test]
fn wrong_input() {
    let env = Env::new();
    for (args, what) in [
        (&["text", "structure", "  \n"][..], "empty"),
        (
            &[
                "text",
                "structure",
                "Das ist ein Text und er ist nicht auf Englisch.",
            ],
            "supported are English, Russian and Chinese",
        ),
        (
            &["text", "structure", "--format", "rst", "x"],
            "known: plain, markdown, org",
        ),
        (
            &["text", "structure", "--file", "/no/such/file"],
            "cannot read",
        ),
    ] {
        let (code, _, err) = env.run(args);
        assert_eq!(code, 2, "{args:?}: {err}");
        assert!(err.contains(what), "{args:?}: {err}");
    }
}

// ------------------------------------------------------------------ text repair

const RAW: &str = "The ferry leaves the small harbour at six in the morn-\ning, long before the first buses arrive and\n\n17\n\n| ~\n\n\
    before the well-\nsaid words of the keeper. In winter\n\nFig. 2. The deck.\n\nthe deck is covered with ice.\n\nsto kn\n";
const CLEAN: &str = "The ferry leaves the small harbour at six in the morning, long before the first buses arrive and before the well-said words of the keeper. In winter the deck is covered with ice.\n\nFig. 2. The deck.\n\nsto kn\n";

fn read(p: &str) -> String {
    std::fs::read_to_string(p).unwrap()
}

#[test]
fn repair_prints_the_text_and_says_what_was_done() {
    let env = Env::new();
    let f = file(&env, "scan.txt", RAW);
    let (code, out, err) = env.run(&["text", "repair", "--file", &f]);
    assert_eq!((code, out.as_str()), (0, CLEAN), "{err}");
    insta::assert_snapshot!(err);
    assert_eq!(read(&f), RAW);
    assert_eq!(env.run_with_stdin(&["text", "repair"], RAW).1, CLEAN);
    // Once more: nothing to do.
    let (code, out, err) = env.run(&["text", "repair", CLEAN]);
    assert_eq!((code, out.as_str()), (0, CLEAN));
    assert!(err.starts_with("This text needs no repair.\n"), "{err}");
}

#[test]
fn the_changes_are_listed_and_can_be_refused() {
    let env = Env::new();
    let f = file(&env, "scan.txt", RAW);
    let (_, out, err) = env.run(&["text", "repair", "--file", &f, "--list"]);
    insta::assert_snapshot!(out);
    assert!(!err.contains("See them with"), "{err}");
    let some = env.run(&[
        "text",
        "repair",
        "--file",
        &f,
        "--refuse",
        "c1,move_caption",
    ]);
    assert!(
        some.1
            .starts_with("The ferry leaves the small harbour at six in the morn-\ning"),
        "{}",
        some.1
    );
    assert!(
        some.1
            .contains("In winter\n\nFig. 2. The deck.\n\nthe deck"),
        "{}",
        some.1
    );
    let all = "join_lines,join_word,keep_hyphen,page_number,noise,move_caption";
    let (code, out, err) = env.run(&["text", "repair", "--file", &f, "--refuse", all]);
    assert_eq!((code, out.as_str()), (0, RAW));
    assert!(err.contains("all of them were refused"), "{err}");
    let (code, _, err) = env.run(&["text", "repair", "--file", &f, "--refuse", "c99"]);
    assert_eq!(code, 2);
    assert!(err.contains("there is no change 'c99'"), "{err}");
}

#[test]
fn repair_as_json() {
    let env = Env::new();
    let (code, v) = env.json(&["text", "repair", "--refuse", "noise", RAW]);
    assert_eq!(code, 0);
    assert_eq!(
        (&v["lang"], &v["nothing_to_do"]),
        (&"en".into(), &false.into())
    );
    assert_eq!(v["counts"]["page_number"], 1);
    assert!(v["counts"]["noise"].is_null());
    let c = &v["changes"][0];
    assert_eq!(
        (&c["id"], &c["kind"], &c["certain"], &c["line"]),
        (&"c1".into(), &"join_word".into(), &true.into(), &1.into())
    );
    assert_eq!(
        (&c["before"], &c["after"]),
        (&"morn- / ing".into(), &"morning".into())
    );
    assert_eq!(v["doubtful_lines"][0]["text"], "sto kn");
}

#[test]
fn repair_saves_only_where_it_is_told_to() {
    let env = Env::new();
    let f = file(&env, "scan.txt", RAW);
    let new = env
        .t
        .dir
        .path()
        .join("clean.txt")
        .to_str()
        .unwrap()
        .to_owned();
    let (code, out, err) = env.run(&["text", "repair", "--file", &f, "--out", &new]);
    assert_eq!((code, out.as_str()), (0, ""), "{err}");
    assert_eq!((read(&new).as_str(), read(&f).as_str()), (CLEAN, RAW));
    // An existing file stays, also the original.
    for p in [&new, &f] {
        let (code, _, err) = env.run(&["text", "repair", "--file", &f, "--out", p]);
        assert_eq!(code, 2);
        assert!(err.contains("exists"), "{err}");
    }
    assert_eq!(read(&f), RAW);
    // The original only after a yes.
    let (code, _, err) = env.run(&["text", "repair", "--file", &f, "--replace"]);
    assert_eq!((code, read(&f).as_str()), (2, RAW), "{err}");
    assert!(err.contains("--yes"), "{err}");
    let (code, _, err) = env.run(&["text", "repair", "--replace", RAW]);
    assert_eq!(code, 2, "{err}");
    let mut asks = Env::new();
    asks.extra_env
        .push(("OFFLINEGLOSS_TEST_TERMINAL".into(), "1".into()));
    let g = file(&asks, "scan.txt", RAW);
    let (code, _, err) = asks.run_with_stdin(&["text", "repair", "--file", &g, "--replace"], "n\n");
    assert_eq!((code, read(&g).as_str()), (0, RAW), "{err}");
    let (code, _, err) = asks.run_with_stdin(&["text", "repair", "--file", &g, "--replace"], "y\n");
    assert_eq!((code, read(&g).as_str()), (0, CLEAN), "{err}");
    let (code, out, _) = env.run(&["text", "repair", "--file", &f, "--replace", "--yes"]);
    assert_eq!((code, out.as_str(), read(&f).as_str()), (0, "", CLEAN));
}

#[test]
fn the_doubtful_changes_one_by_one() {
    let mut env = Env::new();
    env.extra_env
        .push(("OFFLINEGLOSS_TEST_TERMINAL".into(), "1".into()));
    let f = file(&env, "scan.txt", RAW);
    let new = env
        .t
        .dir
        .path()
        .join("new.txt")
        .to_str()
        .unwrap()
        .to_owned();
    // Accept the hyphen, refuse the caption, save to a new file.
    let answers = format!("x\na\ns\n{new}\n");
    let (code, out, err) =
        env.run_with_stdin(&["text", "repair", "--file", &f, "--review"], &answers);
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.contains("Please type a, s, A or q."), "{out}");
    assert!(out.contains("well- / said → well-said"), "{out}");
    assert!(
        read(&new).contains("well-said words of the keeper. In winter\n\nFig. 2."),
        "{}",
        read(&new)
    );
    assert_eq!(read(&f), RAW);
    // All, over the existing file after a question.
    let answers = format!("A\n{new}\ny\n");
    let (_, out, err) = env.run_with_stdin(&["text", "repair", "--file", &f, "--review"], &answers);
    assert!(out.contains("exists. Overwrite it?"), "{out}{err}");
    assert_eq!(read(&new), CLEAN);
    // Stopped, nothing chosen: nothing saved.
    let (code, out, _) = env.run_with_stdin(&["text", "repair", "--file", &f, "--review"], "q\n\n");
    assert_eq!((code, read(&f).as_str()), (0, RAW));
    assert!(out.contains("Nothing saved."), "{out}");
    // Without a terminal, and as JSON.
    let plain = Env::new();
    assert_eq!(
        plain.run(&["text", "repair", "--file", &f, "--review"]).0,
        2
    );
    assert_eq!(
        env.run(&["text", "repair", "--json", "--file", &f, "--review"])
            .0,
        2
    );
}

#[test]
fn the_installed_dictionaries_decide_about_hyphens() {
    // The Russian fixture has "книга".
    let text = "Люди в городе говорили, что это была кни-\nга о море.";
    for env in [Env::new(), Env::with_dicts()] {
        let (code, out, err) = env.run(&["text", "repair", text]);
        assert_eq!(code, 0, "{err}");
        assert_eq!(out, "Люди в городе говорили, что это была книга о море.");
    }
}

#[test]
fn texts_that_cannot_be_repaired() {
    let env = Env::new();
    for (text, what) in [
        (" \n", "empty"),
        ("| ~\n\n17\n", "only noise"),
        (
            "Das ist ein Text und er ist nicht auf Englisch.",
            "supported are",
        ),
    ] {
        let (code, out, err) = env.run(&["text", "repair", text]);
        assert_eq!((code, out.as_str()), (2, ""), "{text}");
        assert!(err.contains(what), "{err}");
    }
}

/// FR-014: the check and the list of paragraphs name the repair, and repair nothing.
#[test]
fn raw_text_is_named() {
    let env = Env::new();
    let raw = RAW.repeat(3);
    for command in [["write", "check"], ["text", "structure"]] {
        let (code, _, err) = env.run(&[command[0], command[1], &raw]);
        assert_eq!(code, 0, "{err}");
        assert!(
            err.contains("This looks like raw OCR text; \"offlinegloss text repair\""),
            "{err}"
        );
        assert_eq!(err.matches("raw OCR").count(), 1);
        let (_, _, err) = env.run(&[command[0], command[1], TEXT]);
        assert!(!err.contains("raw OCR"), "{err}");
    }
    let (_, v) = env.json(&["write", "check", &raw]);
    assert_eq!(v["summary"]["looks_raw"], true);
    let (_, v) = env.json(&["write", "check", TEXT]);
    assert!(v["summary"].get("looks_raw").is_none());
}

// ------------------------------------------------------------------ text breaks

const SOURCE: &str = include_str!("../../core/tests/fixtures/structure/en.txt");

/// The source without its paragraphs.
fn solid() -> String {
    SOURCE.trim().replace("\n\n", " ") + "\n"
}

#[test]
fn places_for_paragraphs_with_reasons() {
    let env = Env::new();
    let f = file(&env, "note.txt", &solid());
    let (code, out, err) = env.run(&["text", "breaks", "--file", &f]);
    assert_eq!(code, 0, "{err}");
    insta::assert_snapshot!(out);
    let (_, v) = env.json(&["text", "breaks", "--file", &f]);
    let b = v["breaks"].as_array().unwrap();
    assert_eq!(v["lang"], "en");
    assert_eq!(out.matches("before “").count(), b.len());
    assert!(err.contains(&format!("{} places", b.len())), "{err}");
    let keys: Vec<_> = b[0].as_object().unwrap().keys().collect();
    assert_eq!(keys.len(), 7, "{keys:?}");
    // Nothing to divide.
    let (code, out, _) = env.run(&["text", "breaks", TEXT]);
    assert_eq!(code, 0);
    assert_eq!(
        out,
        "No place for a new paragraph: every paragraph is short enough.\n"
    );
    let (code, _, err) = env.run(&["text", "breaks", "Das ist ein Text und er ist nicht kurz."]);
    assert_eq!(code, 2);
    assert!(err.contains("supported are"), "{err}");
}

#[test]
fn chosen_places_get_a_blank_line() {
    let env = Env::new();
    let f = file(&env, "note.txt", &solid());
    let (_, v) = env.json(&["text", "breaks", "--file", &f]);
    let b = v["breaks"].as_array().unwrap();
    let chars: Vec<char> = solid().chars().collect();
    let at = b[1]["at"].as_u64().unwrap() as usize;
    let (old, new): (String, String) = (chars[..at].iter().collect(), chars[at..].iter().collect());
    let one = format!("{}\n\n{new}", old.trim_end());
    // Printed, by number or id.
    for n in ["2", "b2"] {
        let (code, out, err) = env.run(&["text", "breaks", "--file", &f, "--accept", n]);
        assert_eq!((code, out.as_str()), (0, one.as_str()), "{err}");
        assert!(err.contains("1 blank line inserted"), "{err}");
    }
    // To a new file, and to the original only after a yes.
    let new = env.t.dir.path().join("new.txt");
    let new = new.to_str().unwrap();
    let args = ["text", "breaks", "--file", &f, "--accept", "2"];
    let (code, out, _) = env.run(&[&args[..], &["--out", new]].concat());
    assert_eq!((code, out.as_str(), read(new)), (0, "", one.clone()));
    assert_eq!(read(&f), solid());
    let (code, _, err) = env.run(&[&args[..], &["--replace"]].concat());
    assert_eq!((code, read(&f)), (2, solid()), "{err}");
    let (_, v) = env.json(&args);
    assert_eq!(
        (v["text"].as_str(), v["breaks"].as_array().unwrap().len()),
        (Some(one.as_str()), 1)
    );
    let all = [
        "text",
        "breaks",
        "--file",
        &f,
        "--accept",
        "all",
        "--replace",
        "--yes",
    ];
    assert_eq!(env.run(&all).0, 0);
    assert_eq!(read(&f).matches("\n\n").count(), b.len());
    let (_, out, _) = env.run(&["text", "breaks", "--file", &f]);
    assert!(out.starts_with("No place"), "{out}");
    // Wrong choices.
    for wrong in [
        &["text", "breaks", "--accept", "3", TEXT][..],
        &["text", "breaks", "--accept", "x", TEXT],
        &["text", "breaks", "--out", "no.txt", TEXT],
        &["text", "breaks", "--accept", "all", "--review", TEXT],
        &["text", "breaks", "--accept", "all", "--replace", TEXT],
    ] {
        assert_eq!(env.run(wrong).0, 2, "{wrong:?}");
    }
}

#[test]
fn the_places_one_by_one() {
    let mut env = Env::new();
    env.extra_env
        .push(("OFFLINEGLOSS_TEST_TERMINAL".into(), "1".into()));
    let f = file(&env, "note.txt", &solid());
    let new = env.t.dir.path().join("new.txt");
    let new = new.to_str().unwrap();
    let args = ["text", "breaks", "--file", &f];
    let review = [&args[..], &["--review"]].concat();
    // Skip, accept, stop: only the second one.
    let (code, out, err) = env.run_with_stdin(&review, &format!("x\ns\na\nq\n{new}\n"));
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.contains("Please type a, s, A or q."), "{out}");
    assert!(out.contains("File to save 1 new paragraph to"), "{out}");
    let two = env.run(&[&args[..], &["--accept", "2"]].concat()).1;
    assert_eq!((read(new), read(&f)), (two, solid()));
    // Skip one, then all others.
    let (_, out, err) = env.run_with_stdin(&review, &format!("s\nA\n{new}\ny\n"));
    assert!(out.contains("exists. Overwrite it?"), "{out}{err}");
    let (_, v) = env.json(&args);
    let n = v["breaks"].as_array().unwrap().len();
    assert_eq!(read(new).matches("\n\n").count(), n - 1);
    // Nothing accepted, or no file named: nothing saved.
    let (code, out, _) = env.run_with_stdin(&review, "q\n");
    assert!(code == 0 && out.contains("No changes."), "{out}");
    let (code, out, _) = env.run_with_stdin(&review, "A\n\n");
    assert!(code == 0 && out.contains("Nothing saved."), "{out}");
    assert_eq!(read(&f), solid());
    assert_eq!(Env::new().run(&review).0, 2, "needs a terminal");
}

/// FR-001, FR-008: assumed paragraphs are marked, and the check says that it used them.
#[test]
fn assumed_paragraphs_are_marked() {
    let env = Env::new();
    let (_, out, _) = env.run(&["text", "structure", &solid()]);
    let n = out.lines().filter(|l| l.get(4..5) == Some("~")).count();
    assert!(n > 5, "{out}");
    assert!(
        out.ends_with("~ no blank lines in this part; the paragraphs are assumed\n"),
        "{out}"
    );
    let (_, out, _) = env.run(&["text", "structure", SOURCE]);
    assert!(!out.contains('~'), "{out}");
    let (_, out, _) = env.run(&["write", "check", &solid()]);
    let line = format!(
        "This text has no paragraphs; it was read in {n} assumed ones. The text itself is unchanged."
    );
    assert!(out.contains(&line), "{out}");
    let mixed = format!("{}\n\nWe met there. It was good.", solid());
    let (_, out, _) = env.run(&["write", "check", &mixed]);
    assert!(out.contains("Part of this text has no paragraphs"), "{out}");
    let (_, v) = env.json(&["write", "check", &solid()]);
    assert_eq!(v["summary"]["assumed_paragraphs"], n);
    let (_, out, _) = env.run(&["write", "check", SOURCE]);
    assert!(!out.contains("assumed"), "{out}");
}
