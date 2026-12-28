//! 008 US4: `write review`, `write words`, `write dismissed` and hidden findings
//! (contracts/cli.md). Answers are piped in; `OFFLINEGLOSS_TEST_TERMINAL` replaces the
//! check for a terminal.

mod common;

use common::{Env, finish, interrupt, read_until, write_stdin};
use offlinegloss_core::test_util::llm::{Script, ScriptedTurn};

const MAIL: &str = "Subject: Contract for May\n\nHi Anna,\n\nWe utilize the new contract. In order to \
                    start, send me the form. We commence today.\n\nBest regards,\nTom\n";

fn env() -> Env {
    let mut e = Env::new();
    e.extra_env
        .push(("OFFLINEGLOSS_TEST_TERMINAL".into(), "1".into()));
    std::fs::write(file(&e), MAIL).unwrap();
    e
}

fn file(e: &Env) -> String {
    e.t.dir.path().join("mail.txt").to_str().unwrap().to_owned()
}

fn text(e: &Env) -> String {
    std::fs::read_to_string(file(e)).unwrap()
}

fn review(e: &Env, extra: &[&str], answers: &str) -> (i32, String, String) {
    let f = file(e);
    let mut a = vec!["write", "review", "--file", &f];
    a.extend_from_slice(extra);
    e.run_with_stdin(&a, answers)
}

#[test]
fn one_of_each_decision() {
    let e = env();
    // Use the suggestion, dismiss, edit; then save.
    let (code, out, err) = review(&e, &[], "1\nd\ne\nstart\ny\n");
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.contains("We [utilize] the new contract."), "{out}");
    assert!(out.contains("1) use"), "{out}");
    assert!(out.contains("Save 2 changes to"), "{out}");
    assert!(out.contains("commence → start"), "{out}");
    assert_eq!(
        text(&e),
        MAIL.replace("utilize", "use").replace("commence", "start")
    );

    // The dismissed finding is hidden and counted; the number of findings agrees.
    let f = file(&e);
    let (_, out, err) = e.run(&["write", "check", "--file", &f]);
    assert!(out.contains("Nothing found."), "{out}");
    assert!(err.contains("1 dismissed finding hidden"), "{err}");
    let (_, v) = e.json(&["write", "check", "--file", &f]);
    assert_eq!(v["summary"]["hidden"], 1);
    assert_eq!(v["findings"].as_array().unwrap().len(), 0);
    let (_, out, _) = e.run(&["write", "check", "--file", &f, "--show-hidden"]);
    assert!(
        out.contains("(hidden)") && out.contains("[In order to¹]"),
        "{out}"
    );
    let (code, _, _) = e.run(&["write", "wordings", "--file", &f, "--finding", "1"]);
    assert_eq!(code, 1);

    // Restore it.
    let (code, out, _) = review(&e, &["--show-hidden"], "r\n");
    assert_eq!(code, 0);
    assert!(
        out.contains("[r]estore") && out.contains("No changes."),
        "{out}"
    );
    let (_, v) = e.json(&["write", "check", "--file", &f]);
    assert_eq!(v["summary"]["hidden"], 0);
    assert_eq!(v["findings"].as_array().unwrap().len(), 1);
}

#[test]
fn nothing_is_written_without_a_yes() {
    let e = env();
    for answers in [
        "1\nq\n\n",
        "1\nq\nn\n",
        "1\n1\n1\n",
        "1\n",
        "\n\n\n",
        "q\n",
        "",
    ] {
        let (code, out, err) = review(&e, &[], answers);
        assert_eq!(code, 0, "{answers:?} {out}{err}");
        assert!(
            out.contains("Nothing saved.") || out.contains("No changes."),
            "{answers:?} {out}"
        );
        assert_eq!(text(&e), MAIL, "{answers:?}");
    }
}

#[cfg(unix)]
#[test]
fn ctrl_c_asks_about_the_changes() {
    let e = env();
    let f = file(&e);
    for (answer, code) in [("\n", 130), ("y\n", 0)] {
        let mut child = e.spawn(&["write", "review", "--file", &f]);
        read_until(&mut child, "[q]uit >");
        write_stdin(&mut child, "1\n");
        read_until(&mut child, "[q]uit >");
        interrupt(&child);
        let seen = read_until(&mut child, "[y/N]");
        assert!(seen.contains("utilize → use"), "{seen}");
        write_stdin(&mut child, answer);
        let (c, out, err) = finish(child);
        assert_eq!(c, code, "{out}{err}");
        assert_eq!(text(&e) == MAIL, code == 130);
    }
    // Ctrl-C at the last question writes nothing.
    std::fs::write(&f, MAIL).unwrap();
    let mut child = e.spawn(&["write", "review", "--file", &f]);
    write_stdin(&mut child, "1\nq\n");
    read_until(&mut child, "[y/N]");
    interrupt(&child);
    read_until(&mut child, "Nothing saved.");
    assert_eq!(finish(child).0, 130);
    assert_eq!(text(&e), MAIL);
}

#[test]
fn a_file_changed_meanwhile_is_not_overwritten() {
    let e = env();
    let f = file(&e);
    let mut child = e.spawn(&["write", "review", "--file", &f]);
    write_stdin(&mut child, "1\nq\n");
    read_until(&mut child, "[y/N]");
    std::fs::write(&f, "Someone else").unwrap();
    write_stdin(&mut child, "y\n\n");
    let (code, _, err) = finish(child);
    assert_eq!(code, 4, "{err}");
    assert!(
        err.contains("has changed") && err.contains("--out"),
        "{err}"
    );
    assert_eq!(text(&e), "Someone else");

    // The decisions can go to another file.
    std::fs::write(&f, MAIL).unwrap();
    let mut child = e.spawn(&["write", "review", "--file", &f]);
    write_stdin(&mut child, "1\nq\n");
    read_until(&mut child, "[y/N]");
    std::fs::write(&f, "Someone else").unwrap();
    let other = e.t.dir.path().join("other.txt");
    write_stdin(&mut child, &format!("y\n{}\n", other.display()));
    assert_eq!(finish(child).0, 0);
    assert!(
        std::fs::read_to_string(&other)
            .unwrap()
            .contains("We use the")
    );
}

#[test]
fn saving_to_another_file() {
    let e = env();
    let out_file = e.t.dir.path().join("new.txt");
    let o = out_file.to_str().unwrap();
    let (code, out, _) = review(&e, &["--out", o], "1\nq\ny\n");
    assert_eq!(code, 0);
    assert!(out.contains("new.txt"), "{out}");
    assert_eq!(text(&e), MAIL);
    let saved = std::fs::read_to_string(&out_file).unwrap();
    assert_eq!(saved, MAIL.replace("utilize", "use"));

    // It exists now: asked before it is overwritten.
    let (_, out, _) = review(&e, &["--out", o], "e\napply\nq\ny\n\n");
    assert!(out.contains("exists. Overwrite it?"), "{out}");
    assert_eq!(std::fs::read_to_string(&out_file).unwrap(), saved);
    review(&e, &["--out", o], "e\napply\nq\ny\ny\n");
    assert!(
        std::fs::read_to_string(&out_file)
            .unwrap()
            .contains("We apply the")
    );
}

#[test]
fn wordings_are_offered_as_numbers() {
    let e = env();
    e.model("tiny");
    e.set_script(&Script::turns(vec![ScriptedTurn::text(&[
        r#"{"wordings":["We use our contract by [day]."]}"#,
    ])]));
    let (code, out, err) = review(&e, &[], "w\n2\nq\ny\n");
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.contains("2) We use our contract by [day]."), "{out}");
    assert!(out.contains("Placeholders such as"), "{out}");
    assert!(text(&e).contains("\n\nWe use our contract by [day]. In order to"));

    // Without a model the review goes on.
    let e = env();
    let (code, out, err) = review(&e, &[], "w\n1\nq\ny\n");
    assert_eq!(code, 0, "{out}{err}");
    assert!(err.contains("note: no wordings"), "{err}");
    assert!(text(&e).contains("We use the new"));
}

#[test]
fn model_findings_are_reviewed_too() {
    let e = env();
    e.model("tiny");
    let part =
        r#"{"what":"send me the form","who":"Anna","by_when":"","thanks":"","main_message":""}"#;
    let turns = || {
        Script::turns(
            [part, r#"{"words":"","tone":"fits","reason":"Fine."}"#, "[]"]
                .iter()
                .map(|t| ScriptedTurn::text(&[t]))
                .collect(),
        )
    };
    e.set_script(&turns());
    let args = ["--ai", "--intent", "request"];
    // Three rule findings, then the missing date and thanks, which have no place.
    let (code, out, err) = review(&e, &args, "s\ns\ns\nd\ns\n");
    assert_eq!(code, 0, "{out}{err}");
    let last = out.rfind("[d]ismiss").unwrap();
    assert!(!out[last - 40..last].contains("[e]dit"), "{out}");

    // The dismissed one is also hidden in the AI part of a check.
    e.set_script(&turns());
    let f = file(&e);
    let mut a = vec!["write", "check", "--file", &f];
    a.extend(args);
    let (_, v) = e.json(&a);
    assert_eq!(v["summary"]["hidden"], 1);
    assert_eq!(v["summary"]["by_category"]["missing_part"], 1);
    e.set_script(&turns());
    let (_, out, err) = e.run(&a);
    assert!(out.contains("AI check: 1 finding ·"), "{out}");
    assert!(err.contains("1 dismissed finding hidden"), "{err}");
}

#[test]
fn needs_a_terminal_and_a_readable_file() {
    let e = Env::new();
    std::fs::write(file(&e), MAIL).unwrap();
    let (code, _, err) = review(&e, &[], "1\ny\n");
    assert_eq!(code, 2);
    assert!(err.contains("terminal"), "{err}");
    assert_eq!(text(&e), MAIL);

    let e = env();
    assert_eq!(e.run(&["write", "review", "--file", "/no/such/file"]).0, 2);
    assert_eq!(e.run(&["write", "review"]).0, 2);
    let f = file(&e);
    assert_eq!(e.run(&["--json", "write", "review", "--file", &f]).0, 2);
}

#[cfg(target_os = "linux")]
#[test]
fn works_on_a_real_terminal() {
    let e = Env::new();
    std::fs::write(file(&e), MAIL).unwrap();
    let f = file(&e);
    let (code, out) = e.run_tty(&["write", "review", "--file", &f], "1\nq\ny\n");
    assert_eq!(code, 0, "{out}");
    assert_eq!(text(&e), MAIL.replace("utilize", "use"));
}

#[test]
fn own_words_and_dismissed() {
    let e = Env::with_dicts();
    let (code, out, _) = e.run(&["write", "words", "add", "Kubelet", "e2e"]);
    assert_eq!((code, out.as_str()), (0, "Added 2 words.\n"));
    assert_eq!(e.run(&["write", "words", "list"]).1, "e2e\nkubelet\n");
    assert_eq!(e.json(&["write", "words", "list"]).1[1]["word"], "kubelet");
    assert_eq!(e.run(&["write", "words", "add", "two words"]).0, 2);
    assert_eq!(e.run(&["write", "words", "remove", "other"]).0, 1);
    assert_eq!(e.run(&["write", "words", "remove", "e2e"]).0, 0);

    assert_eq!(e.json(&["write", "dismissed", "count"]).1["dismissed"], 0);
    assert_eq!(e.run(&["write", "dismissed", "clear"]).0, 2);
    let (code, out, _) = e.run(&["write", "dismissed", "clear", "--yes"]);
    assert_eq!((code, out.as_str()), (0, "Cleared 0 dismissed findings.\n"));
}

/// An unknown word, for this text or for all.
#[test]
fn unknown_words_can_be_allowed_everywhere() {
    let mut e = Env::with_dicts();
    e.extra_env
        .push(("OFFLINEGLOSS_TEST_TERMINAL".into(), "1".into()));
    std::fs::write(file(&e), "The zorblat is here. A zorblat left.\n").unwrap();
    let f = file(&e);
    let unknown = |e: &Env| {
        let (_, v) = e.json(&["write", "check", "--file", &f]);
        let all = v["findings"].as_array().unwrap().clone();
        all.iter()
            .flat_map(|f| f["places"].as_array().unwrap().clone())
            .filter(|p| p["quote"] == "zorblat")
            .count()
    };
    assert_eq!(unknown(&e), 2);
    // Skip what comes before the word, if anything.
    let before = {
        let (_, v) = e.json(&["write", "check", "--file", &f]);
        v["findings"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|f| f["places"].as_array().unwrap())
            .filter(|p| p["start"].as_u64().unwrap() < 4)
            .count()
    };
    let skip = "s\n".repeat(before);
    review(&e, &[], &format!("{skip}d\nt\nq\n"));
    assert_eq!(unknown(&e), 1);
    e.run(&["write", "dismissed", "clear", "--yes"]);
    let (code, out, err) = review(&e, &[], &format!("{skip}d\na\nq\n"));
    assert_eq!(code, 0, "{out}{err}");
    assert_eq!(unknown(&e), 0);
    assert_eq!(e.run(&["write", "words", "list"]).1, "zorblat\n");
}

/// SC-007: after a review with every kind of decision, no words of the text are stored.
#[test]
fn a_review_stores_no_text() {
    let e = env();
    review(&e, &[], "1\nd\ne\nstart\ny\n");
    let mut dirs = vec![e.t.paths.data_dir().to_path_buf()];
    while let Some(d) = dirs.pop() {
        for f in std::fs::read_dir(d).unwrap() {
            let p = f.unwrap().path();
            if p.is_dir() {
                dirs.push(p);
            } else if p.file_name().unwrap() != "mail.txt" {
                let bytes = std::fs::read(&p).unwrap();
                for w in ["utilize", "Contract", "In order to", "Anna"] {
                    let found = bytes
                        .windows(w.len())
                        .any(|b| b.eq_ignore_ascii_case(w.as_bytes()));
                    assert!(!found, "{w} in {}", p.display());
                }
            }
        }
    }
}

/// 010 (FR-019): `write review` takes `--only` and `--section` like `write check`.
#[test]
fn review_with_only_and_sections() {
    let e = env();
    let doc = "# Costs\n\nWe utilize the tool.\n\n# Plans\n\nWe commence today.\n";
    std::fs::write(file(&e), doc).unwrap();
    // Only the section "Plans": the first question is about "commence".
    let (code, out, err) = review(&e, &["--section", "Plans"], "q\n");
    assert_eq!(code, 0, "{out}{err}");
    assert!(
        out.contains("[commence]") && !out.contains("[utilize]"),
        "{out}"
    );
    let (code, out, _) = review(&e, &["--only", "passive"], "q\n");
    assert_eq!(code, 0);
    assert!(
        !out.contains("[utilize]") && !out.contains("[commence]"),
        "{out}"
    );
    let (code, _, err) = review(&e, &["--section", "Budget"], "");
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("Costs") && err.contains("Plans"), "{err}");
}

/// 011 US1: `--paragraph` and Org files in the review.
#[test]
fn review_of_chosen_paragraphs() {
    let mut e = env();
    let f = e.t.dir.path().join("p.org");
    let org =
        "* Costs\n:PROPERTIES:\n:NOTE: utilize\n:END:\nWe utilize the tool.\n\nWe commence it.\n";
    std::fs::write(&f, org).unwrap();
    let path = f.to_str().unwrap().to_owned();
    let run = |e: &mut Env, extra: &[&str], answers: &str| {
        e.run_with_stdin(
            &[&["write", "review", "--file", &path][..], extra].concat(),
            answers,
        )
    };
    let (code, _, err) = run(&mut e, &["--paragraph", "7"], "");
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("there is no paragraph 7"), "{err}");
    let (code, out, err) = run(&mut e, &["--paragraph", "2"], "1\ny\n");
    assert_eq!(code, 0, "{out}{err}");
    assert!(
        out.contains("“Costs” · paragraph 2 “We commence it.”"),
        "{out}"
    );
    assert!(!out.contains("utilize"), "{out}");
    assert_eq!(
        std::fs::read_to_string(&f).unwrap(),
        org.replace("commence", "start")
    );
}

/// An edit that removes the chosen paragraph does not end the review.
#[test]
fn a_chosen_paragraph_can_disappear() {
    let e = env();
    let f = e.t.dir.path().join("p.md");
    std::fs::write(&f, "It is good.\n\nUtilize.\n").unwrap();
    let path = f.to_str().unwrap();
    let args = ["write", "review", "--file", path, "--paragraph", "2"];
    let (code, out, err) = e.run_with_stdin(&args, "e\n-\ny\n");
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.contains("Saved 1 change"), "{out}");
    let left = std::fs::read_to_string(&f).unwrap();
    assert!(!left.contains("Utilize"), "{left}");
}

/// 011 US4: a number puts a blank line into the file and changes nothing else.
#[test]
fn a_long_paragraph_is_divided_by_number() {
    let e = env();
    let long = "Склад открылся в июле. Все товары лежат на складе. На складе есть надписи. Водители \
                выбирают смену. Первая смена начинается в шесть. Водители любят раннюю смену.";
    let before = format!("Прочитайте это.\n\n{long}\n");
    std::fs::write(file(&e), &before).unwrap();
    let args = ["--profile", "email"];
    // Skipped: nothing to save.
    let (code, out, err) = review(&e, &args, "s\n");
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("Only the paragraphs were checked."), "{out}");
    assert!(out.contains("1) A new paragraph could start at “"), "{out}");
    assert!(out.contains("[1] new paragraph"), "{out}");
    assert!(!out.contains("[w]ordings"), "{out}");
    assert_eq!(text(&e), before);

    let (code, out, err) = review(&e, &args, "1\ny\n");
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.contains("new paragraph at “Водители"), "{out}");
    let new = before.replace("надписи. Водители", "надписи.\n\nВодители");
    assert_eq!(text(&e), new);

    // Dismissed: hidden from later checks.
    std::fs::write(file(&e), &before).unwrap();
    assert_eq!(review(&e, &args, "d\n").0, 0);
    let f = file(&e);
    let (_, v) = e.json(&["write", "check", "--file", &f, "--profile", "email"]);
    assert_eq!(v["summary"]["hidden"], 1, "{v}");
    assert!(v["findings"].as_array().unwrap().is_empty());
}
