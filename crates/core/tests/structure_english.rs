//! 011 T002: how English texts are divided and what the rules find in them, recorded before
//! the parser moved to `structure`. Dismissed findings are recognised by their sentence, so
//! this must not change by accident.

use offlinegloss_core::write::eval::eval_set;
use offlinegloss_core::write::text::Document;
use offlinegloss_core::write::{CheckRequest, Profile, Speller, WriteSettings, check_rules};

/// What the evaluation texts do not have.
const MIXED: &str = "# Costs  \n\nPrinter costs in 2025\n\nThe text, e.g. this one. Dr. Smith wrote it at 10.30 p.m. on Monday.\nIt was late!  \n```\nlet x = 1;\n\nlet y;\n```\n| a | b |\n|---|---|\n1. First item\n   goes on here\n2) Second. With two sentences\n- `x. Y` and “Really?” she asked.\n> a quote. of old mail\n> more\nNorda Ltd\nMain Street 5\nHamburg\n\nWell… maybe later. Pens, etc. We left. 我来了。你呢?\n\n***\n\n### Two\n#\tTab\n* star item\n\n    indented text goes on\n~~~\nopen fence. Here";

fn wrap(text: &str, width: usize) -> String {
    let mut out = String::new();
    for line in text.split('\n') {
        let mut n = 0;
        for (i, w) in line.split(' ').enumerate() {
            let len = w.chars().count();
            if i > 0 && n + 1 + len > width {
                out.push('\n');
                n = 0;
            } else if i > 0 {
                out.push(' ');
                n += 1;
            }
            out.push_str(w);
            n += len;
        }
        out.push('\n');
    }
    out
}

fn record(out: &mut String, name: &str, text: &str) {
    for (variant, text, email) in [
        ("document", text.to_owned(), false),
        ("email", text.to_owned(), true),
        ("wrapped", wrap(text, 72), false),
    ] {
        *out += &format!("== {name} {variant}\n");
        let doc = Document::parse(&text, email);
        for b in &doc.blocks {
            *out += &format!("{:?} {}-{}", b.kind, b.span.start, b.span.end);
            for s in &b.sentences {
                *out += &format!(" {}-{}/{}", s.span.start, s.span.end, s.words.len());
            }
            out.push('\n');
        }
        let sections = doc.numbered_sections();
        *out += &format!("sections {}\n", sections.len());
        let mut req = CheckRequest::new(text);
        req.profile = Some(if email {
            Profile::Email
        } else {
            Profile::Document
        });
        let r = check_rules(&req, &WriteSettings::default(), &Speller::default()).unwrap();
        for f in &r.findings {
            let at: Vec<String> = f
                .places
                .iter()
                .map(|p| format!("{}-{}", p.start, p.end))
                .collect();
            *out += &format!("{} {}\n", f.rule, at.join(" "));
        }
    }
}

#[test]
fn english_texts_are_divided_as_before() {
    let set = eval_set();
    let mut out = String::new();
    record(&mut out, "mixed", MIXED);
    for t in &set.texts {
        record(&mut out, &t.id, &t.text);
    }
    for t in &set.overlaps {
        record(&mut out, &t.id, &t.text);
    }
    insta::assert_snapshot!(out);
}
