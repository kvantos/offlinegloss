//! 008 T011: every rule with texts that match and texts that only look like a match.

use offlinegloss_core::CoreError;
use offlinegloss_core::write::{
    Category, CheckRequest, CheckResult, Finding, Intent, Origin, Priority, Profile, Speller,
    WriteSettings, check_rules,
};

fn check_with(text: &str, profile: Profile, s: &WriteSettings) -> CheckResult {
    let mut req = CheckRequest::new(text);
    req.profile = Some(profile);
    check_rules(&req, s, &Speller::default()).unwrap()
}

fn check(text: &str, profile: Profile) -> CheckResult {
    check_with(text, profile, &WriteSettings::default())
}

fn doc(text: &str) -> Vec<Finding> {
    check(text, Profile::Document).findings
}

/// The body in a complete email, without findings of its own.
fn mail(body: &str) -> Vec<Finding> {
    let t = format!("Subject: Budget figures\n\nHi Anna,\n\n{body}\n\nBest regards,\nTom");
    check(&t, Profile::Email).findings
}

fn of<'a>(f: &'a [Finding], rule: &str) -> Vec<&'a str> {
    f.iter()
        .filter(|f| f.rule == rule)
        .flat_map(|f| f.places.iter().map(|p| p.quote.as_str()))
        .collect()
}

fn one<'a>(f: &'a [Finding], rule: &str) -> &'a Finding {
    let v: Vec<_> = f.iter().filter(|f| f.rule == rule).collect();
    assert_eq!(v.len(), 1, "{rule}: {f:#?}");
    v[0]
}

fn words(n: usize) -> String {
    let mut s = vec!["we"; n - 1].join(" ");
    s.insert_str(0, "Now ");
    s + "."
}

#[test]
fn acceptance_simpler_words() {
    let f = doc("We will utilize the new tool in order to make reports.");
    assert_eq!(of(&f, "simpler_word"), ["utilize", "in order to"]);
    assert_eq!(f.len(), 2);
    assert_eq!(f[0].suggestions, ["use"]);
    assert_eq!(f[1].suggestions, ["to"]);
    assert_eq!((f[0].id.as_str(), f[1].id.as_str()), ("r1", "r2"));
    assert!(
        f.iter()
            .all(|f| f.origin == Origin::Rule && !f.reason.is_empty())
    );
    // The capital letter is kept, forms match forms.
    let f = doc("Utilizing it helps. Prior to that we met.");
    assert_eq!(f[0].suggestions, ["Using"]);
    assert_eq!(f[1].suggestions, ["Before"]);
    // Punctuation between the words: not the phrase.
    assert!(doc("We met prior, to be exact.").is_empty());
    assert!(doc("The priority is in order.").is_empty());
}

#[test]
fn long_sentences_depend_on_the_profile() {
    let t = words(24);
    assert_eq!(of(&mail(&t), "long_sentence"), [t.as_str()]);
    assert!(of(&doc(&t), "long_sentence").is_empty());
    assert!(of(&mail(&words(20)), "long_sentence").is_empty());
    assert_eq!(of(&doc(&words(26)), "long_sentence").len(), 1);
    // The reason names both numbers.
    let f = mail(&t);
    let reason = &one(&f, "long_sentence").reason;
    assert!(reason.contains("24") && reason.contains("20"), "{reason}");

    let mut s = WriteSettings::default();
    s.email.sentence_words = Some(25);
    let t = format!("Subject: Budget figures\n\nHi Anna,\n\n{t}\n\nBest regards,\nTom");
    assert!(check_with(&t, Profile::Email, &s).findings.is_empty());
}

#[test]
fn hard_to_read_replaces_long() {
    for t in [
        words(36),
        "The tool, which we bought in March, stopped because the disk was full, although nobody had used it since the last week of May.".into(),
    ] {
        let f = doc(&t);
        assert_eq!(of(&f, "hard_to_read"), [t.as_str()]);
        assert!(of(&f, "long_sentence").is_empty());
    }
    // Long words, not many of them.
    let heavy = "Organizational documentation infrastructure implementation necessarily requires considerable interdepartmental communication, coordination, administration, authorization, standardization and experimentation activities.";
    assert_eq!(of(&doc(heavy), "hard_to_read"), [heavy]);
    assert!(doc("I missed the meeting yesterday, but nobody told me and the invitation was hard to find.").is_empty());
    assert!(doc("Responsibility matters.").is_empty());
    // Commas in a short sentence.
    assert!(doc("We need pens, paper, cups, plates, and chairs.").is_empty());
}

#[test]
fn long_paragraphs() {
    let five = "We left. ".repeat(5);
    let six = "We left. ".repeat(6);
    assert!(doc(five.trim()).is_empty());
    assert_eq!(of(&doc(six.trim()), "long_paragraph"), [six.trim()]);
    // A long body in one paragraph is one finding; with more paragraphs both help.
    let f = mail(six.trim());
    assert_eq!((f.len(), f[0].rule.as_str()), (1, "long_body"));
    let f = mail(&format!("{}\n\nCall me.", six.trim()));
    assert_eq!(f.len(), 2);
}

#[test]
fn filler_and_adverbs() {
    assert_eq!(
        of(&doc("It is really slow. He quickly left."), "filler"),
        ["really", "quickly"]
    );
    assert!(doc("The family can only reply early in July.").is_empty());
    assert!(doc("We met Kelly and Mr. Connolly daily.").is_empty());
    // The longest match is shown alone.
    let f = doc("This is very important for us.");
    assert_eq!(f.len(), 1);
    assert_eq!(of(&f, "simpler_word"), ["very important"]);
}

#[test]
fn passive_voice() {
    let f = doc("The instructions weren't followed.");
    assert_eq!(of(&f, "passive"), ["weren't followed"]);
    assert!(one(&f, "passive").reason.contains("blaming"));
    for (t, q) in [
        ("The file has been sent.", "has been sent"),
        (
            "It was not yet opened. It is always checked.",
            "is always checked",
        ),
        ("The room is being cleaned.", "is being cleaned"),
        (
            "The report was quickly written by Ole.",
            "was quickly written",
        ),
        ("The tool is used by all teams.", "is used"),
    ] {
        assert!(of(&doc(t), "passive").contains(&q), "{t}");
    }
    for t in [
        "She is interested in the job.",
        "We are used to it.",
        "There was need for speed.",
        "The shop is closed.",
        "We are in red.",
        "He was, I finished, late.",
        "They have moved the table.",
        "The code is MIT-licensed.",
    ] {
        assert!(of(&doc(t), "passive").is_empty(), "{t}");
    }
}

#[test]
fn harsh_words_only_in_emails() {
    let t = "You must send it. I want them today.";
    let f = mail(t);
    assert_eq!(of(&f, "harsh"), ["You must", "I want"]);
    assert_eq!(f[0].suggestions[0], "Please");
    assert_eq!(f[1].suggestions, ["I would like"]);
    assert!(doc("The value must be set. You should restart it.").is_empty());
    assert!(of(&mail("This should not have happened."), "harsh").is_empty());
    assert!(of(&mail("You must have seen it."), "harsh").is_empty());
}

#[test]
fn vague_words() {
    assert_eq!(
        of(&doc("Send the relevant files soon."), "vague"),
        ["relevant", "soon"]
    );
    assert!(doc("It comes soon, on 4 May.").is_empty());
    assert!(doc("Someone did something.").is_empty());
}

#[test]
fn mechanics() {
    let f = doc("we left. Then we ran.");
    assert_eq!(of(&f, "lowercase_start"), ["we"]);
    assert_eq!(f[0].suggestions, ["We"]);
    assert!(doc("iPhone sales rose.\n\n- pens\n- paper").is_empty());
    assert!(doc("We use tools, e.g. editors. `cargo` builds it.").is_empty());

    assert!(doc("Run this:\n\n```\nx\n```\n\nor call me.").is_empty());

    let f = mail("It works! Great!! Come.");
    assert_eq!(of(&f, "exclamation"), ["!", "!!"]);
    assert_eq!(f.len(), 1);
    assert!(doc("It works!").is_empty());

    assert_eq!(of(&doc("Do NOT open it."), "all_caps"), ["NOT"]);
    assert_eq!(
        of(&doc("READ THIS FIRST today."), "all_caps"),
        ["READ THIS FIRST"]
    );
    assert!(doc("The PDF and the USA are fine.").is_empty());
}

#[test]
fn consistency() {
    let f = doc("From 12/05/2026 to 2026-05-14 and 12/06/2026.");
    let c = one(&f, "date_format");
    assert_eq!(c.places.len(), 3);
    assert!(c.reason.contains("12/05/2026") && c.reason.contains("2026-05-14"));
    assert_eq!(
        of(&doc("On May 4 and on 5 June."), "date_format"),
        ["May 4", "5 June"]
    );
    assert!(doc("On 4 May and 5 June. You may 3 times.").is_empty());

    assert_eq!(
        of(&doc("It costs 1,200 or 1.300 euros."), "number_format"),
        ["1,200", "1.300"]
    );
    assert_eq!(of(&doc("It is 3.5 or 4,5 m."), "number_format").len(), 2);
    assert!(doc("It costs 1,200 or 3.5 euros, version 1.2.10, in 2026.").is_empty());

    assert_eq!(
        of(
            &doc("Write an email. The e-mail is short."),
            "term_spelling"
        ),
        ["email", "e-mail"]
    );
    assert_eq!(
        of(&doc("We organise it. They organize that."), "term_spelling").len(),
        2
    );
    assert!(doc("Two reports and one report.").is_empty());

    let f = doc("The SLQ is low. Check the SLQ.");
    assert_eq!(one(&f, "abbreviation").places.len(), 2);
    assert!(doc("The service quota (SLQ) is low. Check the SLQ.").is_empty());
    assert!(doc("The PDF is here.").is_empty());
}

#[test]
fn lists_and_series() {
    let f = doc("Tasks:\n\n- opening the file\n- to copy it\n- sending it");
    assert_eq!(one(&f, "parallelism").places.len(), 3);
    assert!(doc("Tasks:\n\n- open the file\n- copy it").is_empty());
    // One item that starts with a name in -ing.
    assert!(doc("- Streaming of events\n- Files\n- Tests").is_empty());
    let f = doc("I like running, swimming and to play.");
    assert_eq!(of(&f, "parallelism"), ["to play"]);
    assert_eq!(f[0].suggestions, ["playing"]);
    assert!(doc("I like running, swimming and playing.").is_empty());

    let t = "- The tool can read\n- The tool can write\n- The tool can print";
    assert_eq!(
        of(&doc(t), "repeated_opening"),
        ["The tool can", "The tool can", "The tool can"]
    );
    assert!(doc("- The tool\n- The file\n- The desk").is_empty());
}

#[test]
fn redundant_words() {
    let f = doc("A total of 12 people came.");
    assert_eq!(of(&f, "redundant"), ["A total of"]);
    let f = doc("The sum total is 5.");
    assert_eq!(f[0].suggestions, ["total"]);
    assert!(doc("The total of the second page is low.").is_empty());
}

#[test]
fn acceptance_email_structure() {
    let subject = "Some long words about the budget figures for the meeting in the autumn";
    assert_eq!(subject.len(), 70);
    let f = check(
        &format!("Subject: {subject}\n\nThe figures are ready."),
        Profile::Email,
    )
    .findings;
    let rules: Vec<_> = f.iter().map(|f| f.rule.as_str()).collect();
    assert_eq!(rules, ["long_subject", "no_greeting", "no_closing"]);
    assert_eq!(f[0].places[0].quote, subject);
    assert!(f[1].places.is_empty() && !f[1].suggestions.is_empty());

    assert!(mail("The figures are ready.").is_empty());
    let rules = |t: &str| -> Vec<String> {
        let t = format!("{t}\n\nHi Anna,\n\nThe figures are ready.\n\nBest,\nTom");
        let f = check(&t, Profile::Email).findings;
        f.into_iter().map(|f| f.rule).collect()
    };
    assert_eq!(rules(""), ["no_subject"]);
    assert_eq!(rules("Subject:"), ["empty_subject"]);
    assert_eq!(rules("Subject: Re: Question"), ["vague_subject"]);
    assert!(rules("Subject: Re: Budget figures").is_empty());
    // Documents need none of this.
    assert!(doc("The figures are ready.").is_empty());
}

#[test]
fn body_length_counts_only_the_body() {
    let five = "We left. ".repeat(5);
    let quoted = format!("{}\n\n> {}", five.trim(), "He came. ".repeat(9));
    assert!(mail(&quoted).is_empty());
    assert_eq!(mail(&format!("{five} We ran."))[0].rule, "long_body");
}

#[test]
fn skipped_parts_have_no_findings() {
    let t = "The text.\n\n> We utilize very old stuff.\n\n```\nutilize\n```\n\nSee `utilize` and https://a.b/utilize.";
    assert!(doc(t).is_empty());
}

#[test]
fn result_summary_order_and_positions() {
    let t = "Um 🎉 it’s “really” slow.\r\n\r\nWe utilize it, and it was sent.\r\n";
    let r = check(t, Profile::Document);
    let chars: Vec<char> = t.chars().collect();
    let mut last = 0;
    for f in &r.findings {
        for p in &f.places {
            let q: String = chars[p.start..p.end].iter().collect();
            assert_eq!(q, p.quote);
        }
        assert!(f.places[0].start >= last);
        last = f.places[0].start;
        assert!(f.suggestions.len() <= 3);
        assert_eq!(f.priority, Priority::Normal);
    }
    assert_eq!(r.findings.len(), 3);
    assert_eq!(r.summary.by_category.values().sum::<usize>(), 3);
    assert_eq!(r.summary.sentences, 2);
    assert_eq!(r.summary.skipped[0].check, "spelling");
    assert!(r.model.is_none() && !r.intent_proposed);
    assert_eq!(r, check(t, Profile::Document));
}

#[test]
fn categories_that_are_off() {
    let s = WriteSettings {
        off: vec![Category::Filler, Category::HardToRead],
        ..Default::default()
    };
    let t = format!("He quickly left. {}", words(40));
    let r = check_with(&t, Profile::Document, &s);
    // Without "hard to read" the sentence is still long.
    assert_eq!(r.findings.len(), 1);
    assert_eq!(r.findings[0].rule, "long_sentence");
    assert_eq!(r.summary.off, [Category::Filler, Category::HardToRead]);
}

#[test]
fn the_intent_selects_the_profile() {
    let mut req = CheckRequest::new("The figures are ready.");
    req.intent = Some(Intent::Request);
    let run = |req: &CheckRequest| {
        check_rules(req, &WriteSettings::default(), &Speller::default()).unwrap()
    };
    assert_eq!(run(&req).profile, Profile::Email);
    req.intent = Some(Intent::Report);
    assert_eq!(run(&req).profile, Profile::Document);
}

#[test]
fn texts_that_are_declined() {
    let run = |t: &str| {
        check_rules(
            &CheckRequest::new(t),
            &WriteSettings::default(),
            &Speller::default(),
        )
    };
    for (t, why) in [
        (" \n\t", "empty"),
        ("Я читаю книгу каждый день.", "English"),
        ("我每天看书。", "English"),
        (
            "Wir haben die Zahlen nicht und der Bericht ist zu spät.",
            "English",
        ),
        ("12345", "English"),
    ] {
        match run(t) {
            Err(CoreError::InvalidInput(m)) => assert!(m.contains(why), "{m}"),
            other => panic!("{t}: {other:?}"),
        }
    }
    assert!(run("The word книга means book, and 书 does too.").is_ok());
    assert!(run(&"We left. ".repeat(11_111)).is_ok());
    assert!(run(&"We left. ".repeat(11_200)).is_err());
}

/// 010 US2 (FR-013): with `only`, rules of other categories do not run and `write.off` is not
/// used.
#[test]
fn only_the_chosen_rules_run() {
    let text = "We utilize the tool in order to help the team. The report was written by Anna.";
    let settings = WriteSettings {
        off: vec![Category::SimplerWord],
        ..WriteSettings::default()
    };
    let run = |only: Option<Vec<Category>>| {
        let req = CheckRequest {
            only,
            ..CheckRequest::new(text)
        };
        let r = check_rules(&req, &settings, &Speller::default()).unwrap();
        let mut c: Vec<Category> = r.findings.iter().map(|f| f.category).collect();
        c.dedup();
        (c, r.summary.off)
    };
    let (all, off) = run(None);
    assert!(
        !all.contains(&Category::SimplerWord) && all.contains(&Category::Passive),
        "{all:?}"
    );
    assert_eq!(off, [Category::SimplerWord]);
    let (chosen, off) = run(Some(vec![Category::SimplerWord]));
    assert_eq!(chosen, [Category::SimplerWord]);
    assert!(!off.contains(&Category::SimplerWord));
}

/// 010 SC-007: the rules check 30,000 characters in under 2 s. Release mode only:
/// `cargo test --release -p offlinegloss-core --test write_rules -- --ignored`.
#[test]
#[ignore = "timing; run in release mode"]
fn thirty_thousand_characters_in_two_seconds() {
    let para = "We utilize the new tool in order to make the reports, and the reports were written by the team in the first quarter. ";
    let mut text = String::new();
    let mut i = 0;
    while text.chars().count() < 30_000 {
        text.push_str(&format!("## Part {i}\n\n{para}{para}{para}\n\n"));
        i += 1;
    }
    let started = std::time::Instant::now();
    let r = check_with(&text, Profile::Document, &WriteSettings::default());
    let took = started.elapsed();
    assert!(!r.findings.is_empty());
    assert!(took < std::time::Duration::from_secs(2), "{took:?}");
}
