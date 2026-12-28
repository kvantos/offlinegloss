//! 008 US4: the working copy of a review and saving it (research R9).

use std::fs;

use offlinegloss_core::write::review::{Review, Source};
use offlinegloss_core::write::{
    CheckRequest, Finding, Origin, Speller, WriteSettings, check_rules,
};

fn found(text: &str) -> Vec<Finding> {
    let r = check_rules(
        &CheckRequest::new(text),
        &WriteSettings::default(),
        &Speller::default(),
    );
    r.unwrap().findings
}

/// The words of every open finding are at its place.
fn consistent(r: &Review) {
    let chars: Vec<char> = r.text().chars().collect();
    let mut c = r.clone();
    while let Some(f) = c.current().cloned() {
        if let Some(p) = f.places.first() {
            assert_eq!(chars[p.start..p.end].iter().collect::<String>(), p.quote);
        }
        c.skip();
    }
}

fn accept(r: &mut Review, new: &str) {
    let p = r.current().unwrap().places[0].clone();
    r.replace(p.start, p.end, new);
    consistent(r);
    let rules = found(r.text());
    r.refresh(rules);
    consistent(r);
}

#[test]
fn accepting_changes_only_the_place() {
    let text = "Äpfel: we utilize it.\r\n\r\nIn order to win,\twe utilize that. \r\n";
    let mut r = Review::new(text.into(), found(text));
    assert_eq!(r.left(), 3);
    accept(&mut r, "use");
    assert_eq!(
        r.text(),
        "Äpfel: we use it.\r\n\r\nIn order to win,\twe utilize that. \r\n"
    );
    assert_eq!(r.left(), 2);
    r.skip();
    accept(&mut r, "use");
    assert_eq!(
        r.text(),
        "Äpfel: we use it.\r\n\r\nIn order to win,\twe use that. \r\n"
    );
    // The skipped one does not come back.
    assert_eq!(r.current(), None);
    assert_eq!(r.changes().len(), 2);
    assert_eq!(r.changes()[0].before, "utilize");
}

#[test]
fn new_text_is_checked_again() {
    let text = "We utilize it. We left.";
    let mut r = Review::new(text.into(), found(text));
    accept(&mut r, "use in order to win");
    assert_eq!(r.current().unwrap().places[0].quote, "in order to");
}

#[test]
fn removing_words_leaves_one_space() {
    for (text, word, want) in [
        ("We just left it.", "just", "We left it."),
        ("We left it now, Ben.", "now", "We left it, Ben."),
        ("Now we left.", "Now", "we left."),
    ] {
        let mut r = Review::new(text.into(), Vec::new());
        let start = text.find(word).unwrap();
        r.replace(start, start + word.len(), "");
        assert_eq!(r.text(), want);
    }
}

/// A model finding about a whole sentence would undo a change inside it; others move.
#[test]
fn findings_of_the_model_move_or_go() {
    let text = "We utilize it. She have left.";
    let model = |start: usize, end: usize| Finding {
        origin: Origin::Model,
        places: vec![offlinegloss_core::write::Place {
            start,
            end,
            quote: text[start..end].into(),
        }],
        ..found(text)[0].clone()
    };
    let mut all = found(text);
    all.extend([model(0, 14), model(15, 29)]);
    let mut r = Review::new(text.into(), all);
    // The sentence comes first, then its word.
    r.skip();
    accept(&mut r, "use");
    assert_eq!(r.left(), 1);
    assert_eq!(r.current().unwrap().places[0].quote, "She have left.");

    // Not decided: gone with the change.
    let mut r = Review::new(text.into(), vec![model(0, 14), model(15, 29)]);
    r.replace(3, 10, "use");
    assert_eq!(r.left(), 1);
    consistent(&r);
}

#[test]
fn a_dismissed_sentence_keeps_its_place_when_a_word_changes() {
    let text = "We utilize it. We left.";
    let mut f = found(text);
    f[0].places[0].start = 0;
    f[0].places[0].end = 14;
    f[0].places[0].quote = text[..14].into();
    let mut r = Review::new(text.into(), f);
    r.dismiss();
    r.replace(3, 10, "use");
    let d: Vec<_> = r.dismissed().collect();
    assert_eq!(d[0].places[0].quote, "We use it.");
}

#[test]
fn saving_is_safe() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mail.txt");
    fs::write(&path, "\u{feff}Old\r\ntext").unwrap();
    let (src, text) = Source::read(&path).unwrap();
    assert_eq!(text, "Old\r\ntext");
    assert!(src.is(&path) && src.is(&dir.path().join("./mail.txt")));

    let other = dir.path().join("new.txt");
    src.save(&other, "New").unwrap();
    assert_eq!(fs::read_to_string(&other).unwrap(), "\u{feff}New");
    assert_eq!(fs::read_to_string(&path).unwrap(), "\u{feff}Old\r\ntext");

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        let link = dir.path().join("link.txt");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        let (src, _) = Source::read(&link).unwrap();
        src.save(&link, "Linked").unwrap();
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(fs::read_to_string(&path).unwrap(), "\u{feff}Linked");
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        // Changed since `src` was read the first time.
    }
    fs::write(&path, "Someone else").unwrap();
    let e = src.save(&path, "Mine").unwrap_err();
    assert!(e.to_string().contains("--out"), "{e}");
    assert_eq!(fs::read_to_string(&path).unwrap(), "Someone else");
    fs::remove_file(&path).unwrap();
    assert!(src.save(&path, "Mine").is_err());
    assert!(src.save(&dir.path().join("no/dir.txt"), "x").is_err());
    // No temporary files are left.
    let left = fs::read_dir(dir.path()).unwrap().filter(|e| {
        let name = e.as_ref().unwrap().file_name();
        name.to_string_lossy().ends_with(".tmp")
    });
    assert_eq!(left.count(), 0);
}

/// 011 US4: a break puts a blank line in place of the white space, and nothing else changes.
#[test]
fn accepting_a_break_changes_only_white_space() {
    let settings = {
        let mut s = WriteSettings::default();
        s.document.paragraph_sentences = Some(4);
        s
    };
    let found = |text: &str| {
        check_rules(&CheckRequest::new(text), &settings, &Speller::default())
            .unwrap()
            .findings
            .into_iter()
            .filter(|f| f.rule == "long_paragraph")
            .collect::<Vec<_>>()
    };
    let bare = |t: &str| t.split_whitespace().collect::<String>();
    let en = "The warehouse opened in July. All goods lie in the warehouse. The warehouse has labels. \
              Drivers choose a shift. The first shift starts at six. Drivers like the early shift. \
              The budget is spent. The bank checks the budget. Next year the budget grows. \
              Visitors like the park. The park has boats. The park closes at nine.";
    let ru = "Склад открылся в июле. Все товары лежат на складе. На складе есть надписи. \
              Водители выбирают смену. Первая смена начинается в шесть. Водители любят раннюю смену. \
              Бюджет потрачен. Банк проверяет бюджет. В новом году бюджет вырастет. \
              Гости любят парк. В парке есть лодки. Парк закрывают в девять.";
    let zh = "仓库七月开放。货物都在仓库里。仓库有标签。司机选择班次。早班六点开始。司机喜欢早班。\
              预算用完了。银行检查预算。明年预算增加。客人喜欢公园。公园里有船。公园九点关门。";
    for (text, nl) in [(en, "\n"), (en, "\r\n"), (ru, "\n"), (zh, "\n")] {
        let text = format!("{text}{nl}");
        let first = &found(&text)[0];
        assert_eq!(first.breaks.len(), 3, "{first:#?}");
        for i in 0..first.breaks.len() {
            let mut r = Review::new(text.clone(), found(&text));
            let b = r.current().unwrap().breaks[i].clone();
            r.break_at(&b);
            r.refresh(found(r.text()));
            consistent(&r);
            assert_eq!(bare(r.text()), bare(&text));
            let blank = format!("{nl}{nl}");
            assert_eq!(r.text().matches(&blank).count(), 1, "{:?}", r.text());
            let after = r.text().split_once(&blank).unwrap().1;
            assert!(after.starts_with(b.quote.trim_end_matches([' ', '…'])));
            assert_eq!(r.changes()[0].paragraph.as_deref(), Some(b.quote.as_str()));
            // What is still too long is asked about again; in the end nothing is.
            while let Some(b) = r.current().map(|f| f.breaks[0].clone()) {
                r.break_at(&b);
                r.refresh(found(r.text()));
            }
            assert!(found(r.text()).is_empty(), "{}", r.text());
            assert_eq!(bare(r.text()), bare(&text));
        }
        let mut r = Review::new(text.clone(), found(&text));
        r.skip();
        assert_eq!((r.text(), r.current()), (text.as_str(), None));
    }
}
