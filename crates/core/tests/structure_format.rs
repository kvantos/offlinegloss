//! 011 T005: one role per line in Markdown and Org (FR-025, SC-013).

use std::path::Path;

use offlinegloss_core::structure::format::{Format, Role, lines};
use offlinegloss_core::structure::{BlockKind, Languages, Structure};
use offlinegloss_core::write::text::Document;

/// `H2 words`, `I words`, `Q`, `F`, `T`, `.` per line.
fn roles(text: &str, format: Format) -> Vec<String> {
    lines(text, format)
        .into_iter()
        .map(|l| match l.role {
            Role::Blank => ".".into(),
            Role::Heading { level, words } => format!("H{level} {}", &text[words]),
            Role::Item { words } => format!("I {}", &text[words]),
            Role::Quote => "Q".into(),
            Role::Fixed => "F".into(),
            Role::Text => "T".into(),
        })
        .collect()
}

#[test]
fn markdown_lines() {
    let t = "# Title\ntext\n* item\n  goes on\n1. one\nb) two\n> said\n| a | b |\n```sh\n# no heading\n\n* no item\n```\n#hashtag\n***\n~~~\nopen";
    assert_eq!(
        roles(t, Format::Markdown),
        [
            "H1 Title", "T", "I item", "T", "I one", "I two", "Q", "F", "F", "F", "F", "F", "F",
            "T", "T", "F", "F"
        ]
    );
    assert_eq!(roles(t, Format::Plain), roles(t, Format::Markdown));
}

#[test]
fn org_lines() {
    let t = "#+TITLE: Year\n#+TODO: NEXT(n) | GONE\n* TODO [#A] Costs of 2026 :work:money:\nDEADLINE: <2026-05-01>\n:PROPERTIES:\n:ID: 5\n:END:\ntext\n** NEXT Plans\n*bold* text\n - item\n * star\n1) one\n# a comment\n#hashtag\n: fixed\n| a | b |\n#+begin_src sh\n* no heading\n\n#+end_src\n#+BEGIN_QUOTE\nsaid\n#+END_QUOTE\n-----\n:not a drawer:";
    assert_eq!(
        roles(t, Format::Org),
        [
            "F",
            "F",
            "H1 Costs of 2026",
            "F",
            "F",
            "F",
            "F",
            "T",
            "H2 Plans",
            "T",
            "I item",
            "I star",
            "I one",
            "F",
            "T",
            "F",
            "F",
            "F",
            "F",
            "F",
            "F",
            "F",
            "Q",
            "F",
            "F",
            "T"
        ]
    );
}

#[test]
fn org_blocks_that_are_not_closed() {
    let t = "text\n#+begin_example\n* a\n\nb";
    assert_eq!(roles(t, Format::Org), ["T", "F", "F", "F", "F"]);
    // `:words:` without `:END:` is text, also when a later heading has a drawer.
    let t = ":note:\ntext\n* Next\n:PROPERTIES:\n:END:";
    assert_eq!(roles(t, Format::Org), ["T", "T", "H1 Next", "F", "F"]);
}

#[test]
fn the_file_name_decides() {
    let of = |n: &str| Format::of_file(Path::new(n));
    assert_eq!(of("a/b.org"), Some(Format::Org));
    assert_eq!(of("B.ORG"), Some(Format::Org));
    assert_eq!(of("a.md"), Some(Format::Markdown));
    assert_eq!(of("a.markdown"), Some(Format::Markdown));
    assert_eq!(of("a.txt"), Some(Format::Plain));
    assert_eq!(of("a"), None);
    assert_eq!("Org".parse::<Format>(), Ok(Format::Org));
    let e = "rst".parse::<Format>().unwrap_err();
    assert_eq!(e, "unknown format 'rst' (known: plain, markdown, org)");
}

pub const MARKDOWN: &str = "# The year\n\nWe paid 12 % more for cloud services. The `a. b` tool was new.\n\n| a | b |\n|---|---|\n\n## Plans\n\nWe will buy two printers. See [the guide](https://a.b/c.d) for more.\n\n- first thing\n- second thing\n\n```\nlet x. Y\n```\n\n> It was said. Often.\n\nThe end is near.";
pub const ORG: &str = "* The year\n:PROPERTIES:\n:ID: x\n:END:\n\nWe paid 12 % more for cloud services. The ~a. b~ tool was new.\n\n| a | b |\n|---+---|\n\n** TODO Plans :next:\n\nWe will buy two printers. See [[https://a.b/c.d][the guide]] for more.\n\n- first thing\n- second thing\n\n#+begin_src rust\nlet x. Y\n#+end_src\n\n#+begin_quote\nIt was said. Often.\n#+end_quote\n\nThe end is near.";

#[test]
fn the_same_text_has_the_same_structure() {
    let of = |t: &'static str, f| {
        let s = Structure::of(t, f, Languages::builtin());
        let headings: Vec<_> = s
            .blocks
            .iter()
            .filter(|b| b.kind == BlockKind::Heading)
            .map(|b| (b.level, &t[b.span.clone()]))
            .collect();
        let paragraphs: Vec<_> = s
            .paragraphs
            .iter()
            .map(|p| (p.number, p.kind, p.sentences, p.heading.clone()))
            .collect();
        (headings, paragraphs)
    };
    let (md, org) = (of(MARKDOWN, Format::Markdown), of(ORG, Format::Org));
    assert_eq!(md, org);
    assert_eq!(md.0, [(1, "The year"), (2, "Plans")]);
    assert_eq!(md.1.len(), 5);
}

/// Before this module, a line such as `#hashtag` made the check run forever.
#[test]
fn a_hash_without_a_space_is_text() {
    for t in [
        "#hashtag",
        "We met.\n#hashtag was used.\n",
        "#",
        "# ",
        "###\n\ntext",
        "#\n#\n",
    ] {
        for email in [false, true] {
            let doc = Document::parse(t, email);
            assert!(!doc.blocks.is_empty(), "{t:?}");
        }
    }
    let d = Document::parse("We met.\n#hashtag was used.", false);
    assert_eq!((d.blocks.len(), d.stats().sentences), (1, 2));
}

#[test]
fn org_marks_are_not_words_or_paths() {
    let words = |t: &str| -> Vec<String> {
        let shape = offlinegloss_core::write::text::Shape {
            email: false,
            format: Format::Org,
        };
        Document::parse(t, shape)
            .sentences()
            .flat_map(|(_, s)| s.words.clone())
            .filter(|w| w.kind == offlinegloss_core::write::text::WordKind::Word)
            .map(|w| w.lower)
            .collect()
    };
    assert_eq!(words("Use =a. B= and ~x y~ here."), ["use", "and", "here"]);
    assert_eq!(
        words("A /very big/ *house* in /etc/hosts."),
        ["a", "very", "big", "house", "in"]
    );
    assert_eq!(
        words("See [[https://a.b/c][the guide]] now."),
        ["see", "the", "guide", "now"]
    );
    assert_eq!(words("a = b. C = d."), ["a", "b", "c", "d"]);
}
