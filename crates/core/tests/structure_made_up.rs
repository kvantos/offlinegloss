//! 011 T004: a language that exists only in this file is recognised and divided, with no
//! change outside (FR-024, SC-011).

use offlinegloss_core::structure::breaks::propose;
use offlinegloss_core::structure::lang::{Function, Script, TopicUnit, Words};
use offlinegloss_core::structure::repair::{ChangeKind, Repair};
use offlinegloss_core::structure::{Format, Language, Languages, Limit, Reading, Structure};

fn set(words: &[&str]) -> std::collections::HashSet<String> {
    words.iter().map(|w| (*w).to_owned()).collect()
}

/// Sentences also end with `¤`, and `mu.` is an abbreviation.
fn lumi(supports: &'static [Function]) -> Language {
    Language {
        code: "x-lumi",
        name: "Lumi",
        script: Script::Latin,
        other_letters: "",
        common_share: Some(0.2),
        end_marks: ".¤",
        tight_end_marks: "",
        space_between_sentences: true,
        space_between_lines: true,
        wrapped_line: 45,
        not_initials: "",
        lower_goes_on: false,
        speech_dash: false,
        words: Words {
            common_words: set(&["lo", "ka", "mi", "su"]),
            abbreviations: set(&["mu"]),
            hyphen_starts: set(&["ka"]),
            caption_words: vec!["Pic.".into()],
            ..Words::default()
        },
        topic_unit: TopicUnit::Prefix(4),
        supports,
    }
}

fn with(l: Language) -> Languages {
    let all = Languages::builtin().iter().cloned().chain([l]).collect();
    Languages::new(all)
}

#[test]
fn it_is_recognised_and_divided() {
    let languages = with(lumi(&Function::ALL));
    let text = "Lo tanera ka mu. Belor sevit su dovane¤ Mi foral lo kesti su merana.\n\n\
        Ka solire mi vetano lo durem¤ Su palite ka nerom.";
    let s = Structure::of(text, Format::Plain, &languages);
    assert_eq!(s.lang, Some("x-lumi"));
    let n: Vec<_> = s.paragraphs.iter().map(|p| (p.sentences, p.lang)).collect();
    assert_eq!(n, [(2, Some("x-lumi")), (2, Some("x-lumi"))]);
    assert_eq!(
        &text[s.blocks[0].sentences[0].clone()],
        "Lo tanera ka mu. Belor sevit su dovane¤"
    );
    // The others do not change.
    let en = "The text is in a language that everyone here can read¤ It has one mark.";
    let s = Structure::of(en, Format::Plain, &languages);
    assert_eq!((s.lang, s.paragraphs[0].sentences), (Some("en"), 1));
    // Without it, the text is not supported.
    assert_eq!(
        Structure::of(text, Format::Plain, Languages::builtin()).lang,
        None
    );
}

/// Its own end mark, hyphens, common words and captions are used (T036).
#[test]
fn it_is_repaired() {
    let languages = with(lumi(&Function::ALL));
    let text = "Lo tanera ka mirano belor sevit su dovane lo kes-\nti merana. Su palite ka-\nsoli nerom lo vetano mi foral.\n\n\
        = \"|\n\nKa solire mi vetano lo durem su\n\nPic. 3. Belor nerom.\n\ntanera ka soli lo mirano¤\n";
    let r = Repair::of(text, Format::Plain, &languages, None).unwrap();
    let r = r.result(&[]).unwrap();
    assert_eq!(
        r.text,
        "Lo tanera ka mirano belor sevit su dovane lo kesti merana. Su palite ka-soli nerom lo vetano mi foral.\n\n\
         Ka solire mi vetano lo durem su tanera ka soli lo mirano¤\n\nPic. 3. Belor nerom.\n"
    );
    assert_eq!(r.lang, "x-lumi");
    let kinds: Vec<_> = r.counts.into_keys().collect();
    use ChangeKind::*;
    assert_eq!(kinds, [JoinLines, JoinWord, KeepHyphen, Noise, MoveCaption]);
    // Without rules for the repair, it says what is missing.
    let some = with(lumi(&[Function::Sentences]));
    let e = Repair::of(text, Format::Plain, &some, None)
        .map(|_| ())
        .unwrap_err();
    assert!(
        e.to_string()
            .contains("not available for texts in Lumi: repair"),
        "{e}"
    );
}

/// Its own end marks, common words and topic unit are used (T045).
#[test]
fn it_gets_breaks() {
    let text = "Lo tanera ka mirano su belor¤ Mi belori lo kesti su taneran. Ka taneru mi foral lo belor¤ \
        Su vetano lo durem ka solire¤ Lo durema mi vetanu su palite. Ka vetani lo nerom su durem.";
    let of = |languages: &Languages| {
        let s = Structure::of(text, Format::Plain, languages);
        let r = Reading {
            languages,
            whole: languages.recognise(text),
            format: Format::Plain,
            limit: Limit::EMAIL,
        };
        propose(text, &s.blocks, &s.paragraphs, &r, Limit::EMAIL)
    };
    let found = of(&with(lumi(&Function::ALL)));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].quote, "Su vetano lo durem ka solire¤");
    // The first four letters are the topic.
    assert_eq!(
        found[0].reason,
        "The text turns from “tanera, belor” to “vetano, durem”."
    );
    // A language without rules for breaks gets none.
    assert_eq!(of(&with(lumi(&[Function::Sentences]))), []);
}

#[test]
fn a_language_with_some_functions_names_the_missing_ones() {
    let l = lumi(&[Function::Sentences]);
    assert!(l.require(Function::Sentences).is_ok());
    let m = l.require(Function::Repair).unwrap_err().to_string();
    assert!(
        m.contains("Lumi: repair, paragraph breaks, too long paragraphs"),
        "{m}"
    );
}
