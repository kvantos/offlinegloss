//! 011 T007: numbers, places and first words of paragraphs, and choosing them.

use offlinegloss_core::structure::paragraphs::choose;
use offlinegloss_core::structure::{Format, Languages, ParagraphChoice, ParagraphKind, Structure};
use offlinegloss_core::write::text::Document;

const TEXT: &str = "Some words before all headings are here.\n\n# Costs\n\nWe paid 12 % more for cloud services in the last year. It was a lot.\n\n```\ncode\n```\n\n- one\n- two\n\n- three\n\n***\n\n> Someone said this. And that.\n\n## Plans\n\nThe last paragraph has a number too.";

#[test]
fn paragraphs_lists_and_quotations_have_numbers() {
    let s = Structure::of(TEXT, Format::Markdown, Languages::builtin());
    let got: Vec<_> = s
        .paragraphs
        .iter()
        .map(|p| {
            (
                p.number,
                p.kind,
                p.sentences,
                p.heading.as_deref(),
                p.first_words.as_str(),
            )
        })
        .collect();
    use ParagraphKind::*;
    assert_eq!(
        got,
        [
            (
                1,
                Paragraph,
                1,
                None,
                "Some words before all headings are here."
            ),
            (
                2,
                Paragraph,
                2,
                Some("Costs"),
                "We paid 12 % more for cloud services"
            ),
            (3, List, 3, Some("Costs"), "one"),
            (
                4,
                Quotation,
                2,
                Some("Costs"),
                "Someone said this. And that."
            ),
            (
                5,
                Paragraph,
                1,
                Some("Plans"),
                "The last paragraph has a number too."
            ),
        ]
    );
    assert_eq!(&TEXT[s.paragraphs[2].span.clone()], "one\n- two\n\n- three");
    assert!(
        s.paragraphs
            .iter()
            .all(|p| !p.assumed && p.lang == Some("en"))
    );
}

#[test]
fn first_words_of_a_language_without_spaces() {
    let t = "照相机的镜头由几片玻璃组成，光线通过它们以后就在底片上形成图像。";
    let s = Structure::of(t, Format::Markdown, Languages::builtin());
    assert_eq!(s.paragraphs[0].first_words.chars().count(), 16);
}

#[test]
fn the_parts_of_an_email_have_no_number() {
    let t = "Subject: Figures\n\nHi Anna,\n\nPlease call me today. It is about the figures.\n\n- one\n- two\n\nThe room is free.\n\nBest regards,\nTom Hill\nNorda";
    let p = Document::parse(t, true).paragraphs();
    let first: Vec<_> = p
        .iter()
        .map(|p| (p.number, p.first_words.as_str()))
        .collect();
    assert_eq!(
        first,
        [
            (1, "Please call me today. It is about the"),
            (2, "one"),
            (3, "The room is free.")
        ]
    );
}

#[test]
fn paragraphs_are_chosen_by_number_and_range() {
    let s = Structure::of(TEXT, Format::Markdown, Languages::builtin());
    let c = |s: &str| s.parse::<ParagraphChoice>().unwrap();
    let numbers = |choices: &[ParagraphChoice]| -> Vec<usize> {
        choose(&s.paragraphs, choices)
            .unwrap()
            .iter()
            .map(|p| p.number)
            .collect()
    };
    assert_eq!(numbers(&[c("4"), c("1-2"), c("2")]), [1, 2, 4]);
    let e = choose(&s.paragraphs, &[c("4-12")]).unwrap_err().to_string();
    assert!(
        e.contains("there is no paragraph 12; the text has 5"),
        "{e}"
    );
    assert!(choose(&s.paragraphs, &[c("0")]).is_err());
    assert!(
        "5-3"
            .parse::<ParagraphChoice>()
            .unwrap_err()
            .contains("empty")
    );
    assert!("x".parse::<ParagraphChoice>().is_err());
    // On the wire: a number, or a range as text.
    let v: Vec<ParagraphChoice> = serde_json::from_str(r#"[7, "3-5", "2"]"#).unwrap();
    assert_eq!(serde_json::to_string(&v).unwrap(), r#"[7,"3-5",2]"#);
    assert!(serde_json::from_str::<ParagraphChoice>(r#""5-3""#).is_err());
}

/// 011 FR-001 (T046): a block that is long in sentences and words is read in assumed
/// paragraphs; one of 12 short sentences is one paragraph.
#[test]
fn a_solid_block_has_assumed_paragraphs() {
    let source = include_str!("fixtures/structure/en.txt");
    let solid = source.trim().replace("\n\n", " ");
    let s = Structure::of(&solid, Format::Plain, Languages::builtin());
    assert!(s.paragraphs.len() > 5);
    assert!(s.paragraphs.iter().all(|p| p.assumed));
    assert_eq!(s.blocks.len(), 1);
    // They cover the block, in order, and only the white space between them is left out.
    let mut end = 0;
    for (i, p) in s.paragraphs.iter().enumerate() {
        assert_eq!(p.number, i + 1);
        assert_eq!(solid[end..p.span.start].trim(), "");
        assert!(p.sentences >= 2);
        end = p.span.end;
    }
    assert_eq!(end, solid.len());
    let short = "We met in the town hall. ".repeat(12);
    let s = Structure::of(&short, Format::Plain, Languages::builtin());
    assert_eq!(s.paragraphs.len(), 1);
    assert!(!s.paragraphs[0].assumed);
}

/// Where words have no spaces, characters tell a heading from a long line without an end mark.
#[test]
fn a_long_line_without_spaces_is_no_heading() {
    let t = "相机的历史\n\n照相机的镜头由几片玻璃组成，光线通过它们以后就在底片上形成图像，这就是照相机的原理\n\n镜头很好。";
    let s = Structure::of(t, Format::Markdown, Languages::builtin());
    let n: Vec<_> = s.paragraphs.iter().map(|p| p.heading.as_deref()).collect();
    assert_eq!(n, [Some("相机的历史"); 2]);
}
