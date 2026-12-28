//! 011 T054 (SC-009): complete, well-divided work texts are left alone by `long_paragraph`,
//! counted for each language. The Russian and Chinese texts were written for this project.

use offlinegloss_core::write::eval::eval_set;
use offlinegloss_core::write::{
    Category, CheckRequest, Profile, Speller, WriteSettings, check_rules,
};

const RU: &str = include_str!("fixtures/structure/texts-ru.txt");
const ZH: &str = include_str!("fixtures/structure/texts-zh.txt");

/// The texts of a file, each after a line `=== email`, `=== report` or `=== note`.
fn texts(file: &str) -> Vec<(Profile, String)> {
    file.split("=== ")
        .filter(|t| !t.is_empty())
        .map(|t| {
            let (kind, text) = t.split_once('\n').unwrap();
            let profile = match kind {
                "email" => Profile::Email,
                "report" | "note" => Profile::Document,
                other => panic!("{other}"),
            };
            (profile, text.trim().to_owned())
        })
        .collect()
}

/// How many of the texts get a finding.
fn reported(name: &str, lang: Option<&str>, texts: &[(Profile, String)]) -> usize {
    let mut n = 0;
    for (profile, text) in texts {
        let req = CheckRequest {
            profile: Some(*profile),
            only: Some(vec![Category::LongParagraph]),
            ..CheckRequest::new(text.clone())
        };
        let r = check_rules(&req, &WriteSettings::default(), &Speller::default()).unwrap();
        assert_eq!(r.summary.lang.as_deref(), lang, "{text}");
        if let Some(f) = r.findings.first() {
            n += 1;
            println!("{name} {profile:?}: {} {:?}", f.reason, f.places);
        }
    }
    println!("{name}: {n} of {}", texts.len());
    n
}

#[test]
fn well_divided_texts_are_left_alone() {
    let en: Vec<_> = eval_set()
        .texts
        .into_iter()
        .filter(|t| t.missing.is_empty() && t.tone_fits)
        .map(|t| (t.intent.profile(), t.text))
        .collect();
    for (name, lang, texts) in [
        ("en", None, en),
        ("ru", Some("ru"), texts(RU)),
        ("zh", Some("zh"), texts(ZH)),
    ] {
        assert!(texts.len() >= if name == "en" { 10 } else { 20 }, "{name}");
        let n = reported(name, lang, &texts);
        assert!(n * 10 <= texts.len(), "{name}: {n} of {}", texts.len());
    }
}
