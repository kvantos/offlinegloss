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
    let six = "We left. ".repeat(6);
    // 011 FR-018: sentences count in emails only.
    assert!(doc(six.trim()).is_empty());
    // A long body in one paragraph is one finding; with more paragraphs both help.
    let f = mail(six.trim());
    assert_eq!((f.len(), f[0].rule.as_str()), (1, "long_body"));
    let f = mail(&format!("{}\n\nCall me.", six.trim()));
    assert_eq!(f.len(), 2);
    // Without the finding about the body, the paragraph is named.
    let run = |only: Option<Vec<Category>>, off: Vec<Category>| {
        let req = CheckRequest {
            only,
            profile: Some(Profile::Email),
            ..CheckRequest::new(six.trim().to_owned())
        };
        let s = WriteSettings {
            off,
            ..WriteSettings::default()
        };
        let f = check_rules(&req, &s, &Speller::default()).unwrap().findings;
        f.into_iter().map(|f| f.rule).collect::<Vec<_>>()
    };
    assert_eq!(
        run(Some(vec![Category::LongParagraph]), vec![]),
        ["long_paragraph"]
    );
    assert!(run(None, vec![Category::Structure]).contains(&"long_paragraph".to_owned()));
}

const LANGS: [&str; 3] = ["en", "ru", "zh"];

/// A paragraph with two topics, the first one shorter.
fn two_topics(lang: &str) -> (String, String) {
    let (a, b) = match lang {
        "en" => (
            "The new warehouse opened in July. All goods now lie in one warehouse. The shelves of the warehouse have labels.",
            "Drivers choose their shift for a month. The first shift starts at six. Most drivers like the early shift. A driver may swap a shift with another driver.",
        ),
        "ru" => (
            "Новый склад открылся в июле. Весь товар лежит на одном складе. Полки склада подписаны.",
            "Водители выбирают смену на месяц. Первая смена начинается в шесть. Многим водителям нравится ранняя смена. Водитель может поменяться сменой с другим водителем.",
        ),
        _ => (
            "新仓库七月开放。所有货物都放在一个仓库里。仓库的货架有标签。",
            "司机提前一个月选择班次。早班六点开始。多数司机喜欢早班。司机可以和别的司机交换班次。",
        ),
    };
    (a.into(), b.into())
}

fn long(lang: &str, sentences: usize) -> String {
    let s = match lang {
        "en" => "We left early. ",
        "ru" => "Мы ушли рано. ",
        _ => "我们走了。",
    };
    s.repeat(sentences).trim().to_owned()
}

/// One paragraph of `n` words in sentences of ten, or `n` characters in Chinese.
fn sized(lang: &str, n: usize) -> String {
    let (word, end, step) = match lang {
        "en" => ("we", ".", 10),
        "ru" => ("мы", ".", 10),
        _ => ("我", "。", 20),
    };
    let space = if lang == "zh" { "" } else { " " };
    let all = vec![word; n];
    let sentences: Vec<String> = all
        .chunks(step)
        .map(|c| {
            let s = c.join(space) + end;
            let first = s.chars().next().unwrap();
            first.to_uppercase().chain(s.chars().skip(1)).collect()
        })
        .collect();
    sentences.join(space)
}

fn overlong(text: &str, p: Profile, s: &WriteSettings) -> Vec<Finding> {
    let mut f = check_with(text, p, s).findings;
    f.retain(|f| f.rule == "long_paragraph");
    f
}

/// 011 US4: one finding for the paragraph, with places where a new one could start.
#[test]
fn an_overlong_paragraph_has_places_to_break_it() {
    let s = WriteSettings::default();
    for lang in LANGS {
        let (a, b) = two_topics(lang);
        let space = if lang == "zh" { "" } else { " " };
        let long = format!("{a}{space}{b}");
        // Another paragraph, so that the body is not one paragraph (`long_body`).
        let text = format!("{}\n\n{long}", self::long(lang, 1));
        let f = overlong(&text, Profile::Email, &s);
        assert_eq!(f.len(), 1, "{lang}: {f:#?}");
        let f = &f[0];
        assert_eq!(f.category, Category::LongSentence);
        assert_eq!(f.places[0].quote, long);
        assert!(f.reason.contains("7 sentences") && f.reason.contains("up to 5"));
        assert!((1..=3).contains(&f.breaks.len()), "{lang}: {f:#?}");
        // The best one is where the topic changes.
        let at = text.find(&b).unwrap();
        assert_eq!(f.breaks[0].at, text[..at].chars().count(), "{lang}: {f:#?}");
        assert!(!f.breaks[0].reason.is_empty());
        let start = f.breaks[0].quote.trim_end_matches([' ', '…']);
        assert!(b.starts_with(start), "{lang}: {start}");
    }
}

#[test]
fn paragraph_limits_in_every_language() {
    let s = WriteSettings::default();
    for lang in LANGS {
        let (most, unit) = if lang == "zh" {
            (350, "characters")
        } else {
            (200, "words")
        };
        let mail = |n| format!("{}\n\n{}", long(lang, 1), long(lang, n));
        assert!(overlong(&mail(5), Profile::Email, &s).is_empty(), "{lang}");
        assert_eq!(overlong(&mail(6), Profile::Email, &s).len(), 1, "{lang}");
        let doc = |text: &str| overlong(text, Profile::Document, &s);
        assert!(doc(&long(lang, 8)).is_empty(), "{lang}");
        assert!(doc(&sized(lang, most)).is_empty(), "{lang}");
        let f = doc(&sized(lang, most + 1));
        assert_eq!(f.len(), 1, "{lang}");
        let reason = &f[0].reason;
        assert!(reason.contains(&format!("{} {unit}", most + 1)), "{reason}");
        assert!(reason.contains(&format!("up to {most}")), "{reason}");
    }
}

#[test]
fn paragraph_settings_in_every_language() {
    for lang in LANGS {
        let text = format!("{}\n\n{}", long(lang, 1), sized(lang, 420));
        for p in [Profile::Email, Profile::Document] {
            let run = |sentences: u32, words: u32| {
                let mut s = WriteSettings::default();
                for l in [&mut s.email, &mut s.document] {
                    l.paragraph_sentences = Some(sentences);
                    l.paragraph_words = Some(words);
                }
                s.validate().unwrap();
                overlong(&text, p, &s)
            };
            assert!(run(0, 0).is_empty(), "{lang}");
            assert_eq!(run(50, 0).len(), 0, "{lang}");
            assert_eq!(run(0, 2000).len(), 0, "{lang}");
            assert!(run(3, 0)[0].reason.contains("sentences"), "{lang}");
            assert!(!run(0, 100)[0].reason.contains("sentences"), "{lang}");
            // Both are passed: still one finding.
            let both = run(3, 100);
            assert_eq!(both.len(), 1, "{lang}");
            assert!(both[0].reason.contains("sentences"), "{lang}");
        }
        // A limit set before this feature stays in force beside the new one.
        let mut s = WriteSettings::default();
        s.document.paragraph_sentences = Some(6);
        assert_eq!(overlong(&long(lang, 7), Profile::Document, &s).len(), 1);
        assert!(overlong(&long(lang, 6), Profile::Document, &s).is_empty());
    }
}

#[test]
fn an_overlong_paragraph_of_few_sentences_has_no_break() {
    for (lang, word, end) in [("en", "we ", "."), ("ru", "мы ", "."), ("zh", "我", "。")] {
        let s = word.repeat(180).trim().to_owned() + end;
        let mut c = s.chars();
        let s: String = c.next().unwrap().to_uppercase().chain(c).collect();
        let text = [s.clone(), s].join(if lang == "zh" { "" } else { " " });
        let f = overlong(&text, Profile::Document, &WriteSettings::default());
        assert_eq!(f.len(), 1, "{lang}");
        assert!(f[0].breaks.is_empty(), "{lang}: {f:#?}");
        let v = serde_json::to_value(&f[0]).unwrap();
        assert!(v.get("breaks").is_none());
    }
}

#[test]
fn only_paragraphs_can_be_overlong() {
    let mut s = WriteSettings::default();
    s.document.paragraph_sentences = Some(5);
    for lang in LANGS {
        let l = long(lang, 9);
        for text in [
            format!("{l}\n\n- {l}\n- {l}"),
            format!("{l}\n\n| {l} | {l} |\n|---|---|\n| {l} | {l} |"),
            format!("{l}\n\n> {l}\n> {l}"),
            format!("{l}\n\n```\n{l}\n{l}\n```"),
        ] {
            let req = CheckRequest {
                profile: Some(Profile::Document),
                format: Some(offlinegloss_core::structure::Format::Markdown),
                ..CheckRequest::new(text.clone())
            };
            let r = check_rules(&req, &s, &Speller::default()).unwrap();
            // The first one, which shows that the text is checked.
            assert_eq!(of(&r.findings, "long_paragraph"), [l.as_str()], "{text}");
        }
    }
}

#[test]
fn long_paragraph_is_chosen_and_switched_off_by_name() {
    let text = format!("{} {}", words(22), long("en", 9));
    let text = format!("We left.\n\n{text}");
    let run = |only: Option<Vec<Category>>, off: Vec<Category>| {
        let req = CheckRequest {
            only,
            profile: Some(Profile::Email),
            ..CheckRequest::new(text.clone())
        };
        let s = WriteSettings {
            off,
            ..WriteSettings::default()
        };
        let f = check_rules(&req, &s, &Speller::default()).unwrap().findings;
        let has = |r: &str| f.iter().any(|f| f.rule == r);
        (has("long_sentence"), has("long_paragraph"))
    };
    use Category::{LongParagraph, LongSentence};
    assert_eq!(run(None, vec![]), (true, true));
    assert_eq!(run(None, vec![LongParagraph]), (true, false));
    // The category has always covered both.
    assert_eq!(run(None, vec![LongSentence]), (false, false));
    assert_eq!(run(Some(vec![LongSentence]), vec![]), (true, true));
    assert_eq!(run(Some(vec![LongParagraph]), vec![]), (false, true));
    assert_eq!("long_paragraph".parse(), Ok(LongParagraph));
    // Clients before 011 do not know the name: it is not in what they read.
    let s = WriteSettings {
        off: vec![LongParagraph, Category::Filler],
        ..WriteSettings::default()
    };
    let r = check_with("We left.", Profile::Document, &s);
    let v = serde_json::to_value(&r.summary).unwrap();
    assert_eq!(v["off"], serde_json::json!(["filler"]));
}

/// 011 FR-020: what is not checked in a text is always said.
#[test]
fn other_languages_say_what_was_not_checked() {
    let s = WriteSettings::default();
    for (lang, text) in [("ru", long("ru", 2)), ("zh", long("zh", 2))] {
        let r = check(&text, Profile::Document);
        assert!(r.findings.is_empty());
        assert_eq!(r.summary.lang.as_deref(), Some(lang));
        assert_eq!((r.summary.sentences, r.summary.grade), (2, 0.0));
        let checks: Vec<&str> = r.summary.not_run.iter().map(|n| n.check.as_str()).collect();
        for c in ["spelling", "grammar", "long_sentence", "hard_to_read"] {
            assert!(checks.contains(&c), "{lang}: {checks:?}");
        }
        assert!(!checks.contains(&"long_paragraph"));
        assert!(r.summary.not_run.iter().all(|n| n.reason == "language"));

        // Chosen checks are named, and only they.
        let only = |c: Category| {
            let req = CheckRequest {
                only: Some(vec![c]),
                ..CheckRequest::new(text.clone())
            };
            let r = check_rules(&req, &s, &Speller::default()).unwrap();
            assert_eq!(r.summary.lang.as_deref(), Some(lang));
            let v: Vec<String> = r.summary.not_run.into_iter().map(|n| n.check).collect();
            v
        };
        assert_eq!(only(Category::Spelling), ["spelling"]);
        assert_eq!(only(Category::Tone), ["tone"]);
        assert!(only(Category::LongParagraph).is_empty());

        // The model reads English.
        let e = offlinegloss_core::write::validate_text(&text).unwrap_err();
        let e = e.to_string();
        assert!(
            e.contains(
                "the AI check reads English texts; for this text there are: write check \
                 without --ai, text structure, text repair, text breaks"
            ),
            "{e}"
        );
    }
    let r = check("We left.", Profile::Document);
    assert_eq!((r.summary.lang, r.summary.not_run.len()), (None, 0));
    let spanish = "El informe no está listo y los datos de la empresa son de ayer.";
    let e = check_rules(&CheckRequest::new(spanish), &s, &Speller::default()).unwrap_err();
    assert!(
        e.to_string()
            .contains("supported are English, Russian and Chinese"),
        "{e}"
    );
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

// ------------------------------------------------------------------ 011: paragraphs, Org

/// 011 FR-003, FR-004.
#[test]
fn findings_name_their_paragraph_and_follow_the_choice() {
    let text = "# Costs\n\nWe utilize the tool.\n\nIt works.\n\n## Plans\n\nIn order to grow, we \
                hire. We utilize it.\n\n- utilize this\n- and that";
    let f = doc(text);
    let places: Vec<_> = f
        .iter()
        .filter(|f| matches!(f.rule.as_str(), "simpler_word" | "filler"))
        .map(|f| (f.paragraph, f.heading.as_deref()))
        .collect();
    assert!(places.contains(&(Some(1), Some("Costs"))), "{f:#?}");
    assert!(places.contains(&(Some(3), Some("Plans"))), "{f:#?}");
    // One paragraph has no number to look for.
    assert!(
        doc("We utilize the tool.")
            .iter()
            .all(|f| f.paragraph.is_none())
    );

    let mut req = CheckRequest::new(text);
    req.profile = Some(Profile::Document);
    req.paragraphs = vec!["3-4".parse().unwrap()];
    let r = check_rules(&req, &WriteSettings::default(), &Speller::default()).unwrap();
    assert!(!r.findings.is_empty());
    for f in &r.findings {
        assert!(matches!(f.paragraph, Some(3 | 4)), "{f:?}");
        let (a, b) = (f.places[0].start, f.places[0].end);
        let quote: String = text.chars().skip(a).take(b - a).collect();
        assert_eq!(quote, f.places[0].quote);
    }
    req.sections = vec!["1".parse().unwrap()];
    let e = check_rules(&req, &WriteSettings::default(), &Speller::default()).unwrap_err();
    assert!(e.to_string().contains("sections or paragraphs"), "{e}");
}

/// 011 FR-025, SC-013: the same report as Markdown and as Org.
#[test]
fn org_gives_the_findings_of_markdown() {
    use offlinegloss_core::structure::Format;
    let md = "# The year\n\nWe utilize the tool. In order to grow, we hire.\n\n| utilize | b |\n\n\
              ## Plans\n\n- We commence today.\n- It is good.\n\n```\nutilize\n```\n\nWe utilize it.";
    let org = "#+TITLE: We utilize\n* The year\n:PROPERTIES:\n:NOTE: utilize\n:END:\n# utilize\n\n\
               We utilize the tool. In order to grow, we hire.\n\n| utilize | b |\n\n\
               ** TODO Plans :utilize:\n\n- We commence today.\n- It is good.\n\n#+begin_src sh\n\
               utilize\n#+end_src\n\nWe utilize it.";
    let of = |text: &str, format| -> Vec<(String, String, Option<usize>, Option<String>)> {
        let mut req = CheckRequest::new(text);
        req.format = Some(format);
        let r = check_rules(&req, &WriteSettings::default(), &Speller::default()).unwrap();
        r.findings
            .into_iter()
            .flat_map(|f| {
                let quotes: Vec<_> = f.places.iter().map(|p| p.quote.clone()).collect();
                quotes
                    .into_iter()
                    .map(move |q| (f.rule.clone(), q, f.paragraph, f.heading.clone()))
            })
            .collect()
    };
    let (a, b) = (of(md, Format::Markdown), of(org, Format::Org));
    assert_eq!(a, b);
    assert_eq!(a.iter().filter(|f| f.1 == "utilize").count(), 2, "{a:#?}");
}

/// 011 FR-014: raw OCR output is named in the summary, and only there.
#[test]
fn raw_text_is_named_in_the_summary() {
    let check = |text: &str| {
        let req = CheckRequest::new(text.to_owned());
        check_rules(&req, &WriteSettings::default(), &Speller::default()).unwrap()
    };
    let raw = "The ferry leaves the small harbour at six in the morn-\ning, long before the first buses arrive.\n".repeat(5);
    assert!(check(&raw).summary.looks_raw);
    let r = check("The ferry leaves the harbour at six.\n\nIt is always on time.");
    assert!(!r.summary.looks_raw);
    assert!(!serde_json::to_string(&r).unwrap().contains("looks_raw"));
}

/// 011 FR-008 (T046): the summary says how many paragraphs are only assumed, and findings
/// name them.
#[test]
fn assumed_paragraphs_are_named_in_the_summary() {
    let check = |text: &str| {
        let req = CheckRequest::new(text.to_owned());
        check_rules(&req, &WriteSettings::default(), &Speller::default()).unwrap()
    };
    let source = include_str!("fixtures/structure/en.txt").trim();
    let solid = source.replace("\n\n", " ") + " We utilize the boat.";
    let r = check(&solid);
    let n = r.summary.assumed_paragraphs;
    assert!(n > 5, "{n}");
    let f = r.findings.iter().find(|f| f.places[0].quote == "utilize");
    assert_eq!(f.unwrap().paragraph, Some(n));
    let r = check(source);
    assert_eq!(r.summary.assumed_paragraphs, 0);
    assert!(!serde_json::to_string(&r).unwrap().contains("assumed"));
}
