//! 011 US2: the repair of raw text (T032 to T035). The sources in `fixtures/structure` were
//! written for this project.

#[path = "common/damage.rs"]
mod damage;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use damage::{Damaged, Kept, damage};
use offlinegloss_core::structure::repair::{
    ChangeKind, Doubt, Known, Repair, RepairResult, looks_raw,
};
use offlinegloss_core::structure::{Format, Languages, Structure};

const SOURCES: [(&str, &str, &[usize]); 3] = [
    (
        "en",
        include_str!("fixtures/structure/en.txt"),
        &[42, 56, 72, 88],
    ),
    (
        "ru",
        include_str!("fixtures/structure/ru.txt"),
        &[42, 56, 72, 88],
    ),
    (
        "zh",
        include_str!("fixtures/structure/zh.txt"),
        &[20, 28, 36],
    ),
];

fn paragraphs(source: &str) -> Vec<&str> {
    source.split("\n\n").map(str::trim).collect()
}

fn repair_with(
    text: &str,
    format: Format,
    known: Option<Known<'_>>,
    refuse: &[&str],
) -> RepairResult {
    let refuse: Vec<String> = refuse.iter().map(|s| (*s).to_owned()).collect();
    Repair::of(text, format, Languages::builtin(), known)
        .and_then(|r| r.result(&refuse))
        .unwrap_or_else(|e| panic!("{e}: {text}"))
}

fn repair(text: &str) -> RepairResult {
    repair_with(text, Format::Plain, None, &[])
}

fn kinds(r: &RepairResult) -> Vec<(ChangeKind, usize)> {
    r.changes.iter().map(|c| (c.kind, c.line)).collect()
}

/// Every made text of a language.
fn made(lang: &str, kept: Kept) -> Vec<(Vec<&'static str>, Damaged)> {
    let (_, source, widths) = SOURCES.into_iter().find(|s| s.0 == lang).unwrap();
    let mut out = Vec::new();
    for seed in 1..=6 {
        for w in widths {
            let p = paragraphs(source);
            let d = damage(&p, seed * 100 + *w as u64, *w, kept, lang != "zh");
            out.push((p, d));
        }
    }
    out
}

#[derive(Debug, Default)]
struct Share(usize, usize);

impl Share {
    fn add(&mut self, ok: bool) {
        self.0 += usize::from(ok);
        self.1 += 1;
    }

    fn percent(&self) -> f64 {
        100.0 * self.0 as f64 / self.1.max(1) as f64
    }
}

#[derive(Debug, Default)]
struct Figures {
    split: Share,
    joined: Share,
    junk: Share,
    /// Lines of text taken for noise.
    lost: Share,
    /// Paragraphs of the result that start where one starts in the source.
    right: Share,
    /// Starts of the source that the result has.
    found: Share,
}

fn measure(lang: &str, kept: Kept) -> Figures {
    let mut f = Figures::default();
    for (_, d) in made(lang, kept) {
        let r = repair(&d.text);
        let at: HashMap<usize, ChangeKind> = r
            .changes
            .iter()
            .filter(|c| {
                use ChangeKind::*;
                matches!(c.kind, JoinLines | JoinWord | KeepHyphen)
            })
            .map(|c| (c.line, c.kind))
            .collect();
        let gone: HashSet<usize> = r
            .changes
            .iter()
            .filter(|c| matches!(c.kind, ChangeKind::PageNumber | ChangeKind::Noise))
            .map(|c| c.line)
            .collect();
        d.junk.iter().for_each(|l| f.junk.add(gone.contains(l)));
        d.lines
            .iter()
            .for_each(|(l, _)| f.lost.add(gone.contains(l)));
        for (l, split) in &d.hyphens {
            if *split {
                f.split.add(at.get(l) == Some(&ChangeKind::JoinWord));
            }
        }
        for (n, (_, first)) in d.lines.iter().enumerate() {
            let joined = n > 0 && at.contains_key(&d.lines[n - 1].0);
            if *first {
                f.found.add(!joined);
            } else {
                f.joined.add(joined);
            }
            if !joined {
                f.right.add(*first);
            }
        }
    }
    f
}

/// SC-003, SC-004 and SC-005, for each language.
#[test]
fn the_made_texts_are_repaired_well_enough() {
    for lang in ["en", "ru", "zh"] {
        for kept in [Kept::BlankLines, Kept::Indents, Kept::Nothing] {
            let f = measure(lang, kept);
            println!(
                "{lang} {kept:?}: split words {:.1} % of {}, lines {:.1} % of {}, noise {:.1} % of {}, \
                 lost {:.2} %, starts right {:.1} %, found {:.1} % of {}",
                f.split.percent(),
                f.split.1,
                f.joined.percent(),
                f.joined.1,
                f.junk.percent(),
                f.junk.1,
                f.lost.percent(),
                f.right.percent(),
                f.found.percent(),
                f.found.1,
            );
            if lang != "zh" {
                assert!(f.split.1 > 300 && f.split.percent() >= 98.0, "{lang} {f:?}");
            }
            assert!(f.joined.percent() >= 95.0, "{lang} {f:?}");
            assert!(f.junk.1 > 50 && f.junk.percent() >= 95.0, "{lang} {f:?}");
            assert!(f.lost.percent() <= 0.5, "{lang} {f:?}");
            // Where both are lost, some starts cannot be seen (R1); printed only.
            if kept != Kept::Nothing {
                assert!(f.right.percent() >= 90.0, "{lang} {f:?}");
                assert!(f.found.percent() >= 90.0, "{lang} {f:?}");
            }
        }
    }
}

// ------------------------------------------------------------------ safety

/// Letters, figures and marks, without white space.
fn solid(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

/// The text without the lines and hyphens that the changes name (FR-010).
fn without(text: &str, r: &RepairResult) -> String {
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    for c in &r.changes {
        let l = &mut lines[c.line - 1];
        match c.kind {
            ChangeKind::PageNumber | ChangeKind::Noise => l.clear(),
            ChangeKind::JoinWord => {
                *l = l
                    .trim_end()
                    .trim_end_matches(['-', '\u{ad}', '¬'])
                    .to_owned();
            }
            _ => {}
        }
    }
    solid(&lines.concat())
}

fn all_made() -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for lang in ["en", "ru", "zh"] {
        for kept in [Kept::BlankLines, Kept::Indents, Kept::Nothing] {
            out.extend(made(lang, kept).into_iter().map(|m| m.1.text));
        }
    }
    out
}

#[test]
fn no_letter_is_lost_and_a_second_repair_changes_nothing() {
    for text in all_made() {
        let r = repair(&text);
        assert_eq!(solid(&r.text), without(&text, &r));
        let again = repair(&r.text);
        assert!(again.nothing_to_do, "{:?}", again.changes);
        assert_eq!(again.text, r.text);
        // The same text gives the same ids.
        assert_eq!(repair(&text), r);
    }
}

#[test]
fn refusing_changes() {
    let all: Vec<&str> = ChangeKind::ALL.iter().map(|k| k.as_str()).collect();
    for text in all_made().into_iter().step_by(5) {
        // All of them: the original, byte for byte.
        let none = repair_with(&text, Format::Plain, None, &all);
        assert_eq!(none.text, text);
        assert!(none.changes.is_empty() && none.counts.is_empty() && !none.nothing_to_do);
        let r = repair(&text);
        // One kind, and single ones.
        let words = repair_with(&text, Format::Plain, None, &["join_word"]);
        assert!(words.changes.iter().all(|c| c.kind != ChangeKind::JoinWord));
        assert_eq!(solid(&words.text), without(&text, &words));
        for c in r.changes.iter().step_by(17) {
            let one = repair_with(&text, Format::Plain, None, &[&c.id]);
            assert!(one.changes.iter().all(|x| x.id != c.id));
            assert_eq!(solid(&one.text), without(&text, &one), "{c:?}");
            // The others keep their ids.
            assert!(one.changes.iter().all(|x| r.changes.contains(x)));
        }
    }
}

#[test]
fn unknown_ids_and_kinds_are_refused() {
    let text = "The lens is a part of the cam-\nera, and it is made of glass.";
    let r = Repair::of(text, Format::Plain, Languages::builtin(), None).unwrap();
    for wrong in ["c2", "c0", "words", ""] {
        let e = r.result(&[wrong.to_owned()]).unwrap_err().to_string();
        assert!(e.contains("no change") && e.contains("join_lines"), "{e}");
    }
    assert_eq!(r.result(&["c1".into()]).unwrap().text, text);
}

#[test]
fn a_page_number_that_stays_keeps_the_halves_apart() {
    let text = "The boat was old and had been repaired so often that\n\n17\n\nhardly any part of it was original any more.\n";
    let r = repair(text);
    assert_eq!(
        r.text,
        "The boat was old and had been repaired so often that hardly any part of it was original any more.\n"
    );
    assert_eq!(
        kinds(&r),
        [(ChangeKind::JoinLines, 1), (ChangeKind::PageNumber, 3)]
    );
    assert_eq!(repair_with(text, Format::Plain, None, &["c2"]).text, text);
    assert_eq!(repair_with(text, Format::Plain, None, &["c2"]).changes, []);
}

#[test]
fn the_line_breaks_of_the_file_stay() {
    let text = "The boat was old and it had been re-\r\npaired many times by all of them. It\r\nwas still good.\r\n";
    let r = repair(text);
    assert_eq!(
        r.text,
        "The boat was old and it had been repaired many times by all of them. It was still good.\r\n"
    );
    let refused = repair_with(text, Format::Plain, None, &["join_word", "join_lines"]);
    assert_eq!(refused.text, text);
}

// ------------------------------------------------------------------ rules

/// Joins a word at `a-` / `b` in a longer text and returns it with its certainty.
fn hyphen(before: &str, a: &str, b: &str, known: Option<Known<'_>>) -> (String, bool) {
    let text = format!("{before} {a}-\n{b}.");
    let r = repair_with(&text, Format::Plain, known, &[]);
    let c = r.changes.last().unwrap();
    assert_eq!(c.before, format!("{a}- / {b}"));
    (c.after.clone(), c.certain)
}

const EN: &str = "The people in the harbour said that this was the";
const RU: &str = "Люди в городе говорили, что это был всё-таки очень";

#[test]
fn hyphens_by_the_order_of_the_rules() {
    let join = |w: &str| (w.to_owned(), true);
    let doubt = |w: &str| (w.to_owned(), false);
    assert_eq!(hyphen(EN, "impor", "tant", None), join("important"));
    // 1. The spelling elsewhere in the text.
    let text = format!("The well-worn path was long. {EN}");
    assert_eq!(hyphen(&text, "well", "worn", None), join("well-worn"));
    // 2. A dictionary.
    let known = |w: &str| ["ice-cold", "resign", "re-sign"].contains(&w);
    assert_eq!(hyphen(EN, "ice", "cold", Some(&known)), join("ice-cold"));
    assert_eq!(hyphen(EN, "re", "sign", Some(&known)), doubt("resign"));
    // 3. The rules of the language.
    assert_eq!(hyphen(EN, "well", "said", None), doubt("well-said"));
    assert_eq!(hyphen(RU, "когда", "то", None), doubt("когда-то"));
    assert_eq!(hyphen(RU, "по", "городски", None), doubt("по-городски"));
    assert_eq!(hyphen(RU, "по", "этому", None), join("поэтому"));
    // "из" and "ка" are also parts of words.
    assert_eq!(hyphen(RU, "из", "вестный", None), join("известный"));
    assert_eq!(hyphen(RU, "бумаж", "ка", None), join("бумажка"));
    // Names and capitals.
    assert_eq!(hyphen(RU, "Нью", "Йорк", None), join("Нью-Йорк"));
    assert_eq!(hyphen(EN, "X", "ray", None), join("X-ray"));
    assert_eq!(hyphen(EN, "HAR", "BOUR", None), join("HARBOUR"));
}

/// T040: the words of the installed dictionaries, in any form and with "ё" or without.
#[test]
fn words_of_the_installed_dictionaries() {
    use offlinegloss_core::backend::local::KnownWords;
    use offlinegloss_core::test_util::TestData;
    assert!(KnownWords::open(&TestData::new().paths).unwrap().is_none());
    let t = TestData::with_fixtures();
    let words = KnownWords::open(&t.paths).unwrap().unwrap();
    assert!(words.has("книга") && words.has("Книга"));
    assert!(!words.has("кни") && !words.has("кни-га"));
}

#[test]
fn soft_hyphens_and_numbers() {
    let r = repair(
        "The people of the harbour met in the li\u{ad}\nbrary in the years 1990-\n1995 and later.",
    );
    assert_eq!(
        r.text,
        "The people of the harbour met in the library in the years 1990-1995 and later."
    );
}

#[test]
fn a_paragraph_goes_on_after_noise() {
    let text = "Мастер поднимается наверх каждую неделю, смазывает\nмеханизм и сверяет\n\n| ~\n° = ©\n\nвремя. Зимой это трудная работа для него одного.\n\nРядом есть небольшой рынок, он открыт с утра.\n";
    let r = repair(text);
    assert_eq!(
        r.text,
        "Мастер поднимается наверх каждую неделю, смазывает механизм и сверяет время. Зимой это трудная работа для него одного.\n\nРядом есть небольшой рынок, он открыт с утра.\n"
    );
    assert_eq!(
        r.counts,
        BTreeMap::from([(ChangeKind::JoinLines, 2), (ChangeKind::Noise, 2)])
    );
}

#[test]
fn lines_with_a_purpose_stay() {
    let prose = "The ferry leaves the small harbour at six in the morning, long before\nthe first buses arrive from the town, and it is nearly always on time.\n";
    let joined = prose.trim_end().replace('\n', " ") + "\n";
    for stays in [
        // Verses, an address, a list, dialogue, a line in capitals, a table.
        "The wind was cold, the night was long,\nThe keeper sang an old, old song\nOf ships that never came again\nAnd harbour lights behind the rain.\n",
        "Anna Smith\n12 Harbour Road\nPort Ellen\n",
        "- bread and butter\n- two apples\n- a bottle of water\n",
        "— Are you coming?\n— Not today.\n",
        "THE OLD LIGHTHOUSE\n",
        "* * *\n",
        "| name | nests |\n|---|---|\n| North | 1200 |\n",
    ] {
        let text = format!("{prose}\n{stays}\n{prose}");
        let r = repair(&text);
        assert_eq!(r.text, format!("{joined}\n{stays}\n{joined}"));
        assert!(repair(&r.text).nothing_to_do, "{stays}");
    }
}

#[test]
fn a_heading_in_capitals_is_not_joined() {
    let r = repair(
        "The boat is painted in spring and it is checked for\nrust as well.\nTHE LIGHTHOUSE\nIt can be seen from a distance of twenty miles and\nmore in winter.\n",
    );
    assert_eq!(
        r.text,
        "The boat is painted in spring and it is checked for rust as well.\n\nTHE LIGHTHOUSE\n\nIt can be seen from a distance of twenty miles and more in winter.\n"
    );
}

#[test]
fn a_line_in_doubt_stays_and_is_listed() {
    let text = "Лодки выходят ещё ночью, а возвращаются на рассвете.\n\nсту нь\n\n1995 1996 1997\n\nРыбаки договорились не ловить весной молодую рыбу.\n";
    let r = repair(text);
    assert_eq!(r.text, text);
    assert!(r.nothing_to_do);
    let lines: Vec<_> = r
        .doubtful_lines
        .iter()
        .map(|d| (d.line, d.text.as_str()))
        .collect();
    assert_eq!(lines, [(3, "сту нь"), (5, "1995 1996 1997")]);
}

/// In a text without signs of OCR, only lines without letters and figures are taken out.
#[test]
fn short_pieces_in_a_good_text_stay() {
    let line = "The ferry leaves the small harbour at six in the morning, as always.\n";
    let text = format!(
        "{}The answer of the server came late\n(< 15 s).\n\n**MCP**\n\nru\n\n{line}",
        line.repeat(8)
    );
    let r = repair_with(&text, Format::Markdown, None, &[]);
    assert_eq!(solid(&r.text), solid(&text));
    assert_eq!(r.counts.get(&ChangeKind::Noise), None);
    assert!(!looks_raw(&text, Format::Markdown, Languages::builtin()));
}

/// Marks and short pieces that end a sentence are never taken for noise.
#[test]
fn the_end_of_a_sentence_is_text() {
    for (text, end) in [
        (
            "The harbour has a new light, a pier (and a very old bell\n).",
            "bell ).",
        ),
        (
            "山谷里还住着几户养蜂的人，他们把蜂箱搬到田边\n。",
            "搬到田边。",
        ),
        (
            "Крестьяне привозят картофель, капусту, яблоки, мёд и\nт. д.",
            "мёд и т. д.",
        ),
    ] {
        let r = repair(text);
        assert!(r.text.ends_with(end), "{}", r.text);
        assert_eq!(r.counts.get(&ChangeKind::Noise), None, "{text}");
    }
}

#[test]
fn a_caption_moves_out_of_the_sentence() {
    let text = "The keeper tests the light on the first Monday of each\nmonth and then he\n\nFig. 3. The lamp in the tower,\nseen from below.\n\nnotes the time in a book. It is never late.\n\nThe rooms are rented to visitors who like the quiet.\n";
    let r = repair(text);
    assert_eq!(
        r.text,
        "The keeper tests the light on the first Monday of each month and then he notes the time in a book. It is never late.\n\nFig. 3. The lamp in the tower, seen from below.\n\nThe rooms are rented to visitors who like the quiet.\n"
    );
    let moved: Vec<_> = r
        .changes
        .iter()
        .filter(|c| c.kind == ChangeKind::MoveCaption)
        .collect();
    assert_eq!(
        (moved.len(), moved[0].certain, moved[0].line),
        (1, false, 4)
    );
    // Refused, it stands where it was, and the sentence stays cut.
    let stays = repair_with(text, Format::Plain, None, &["move_caption"]);
    assert_eq!(
        stays.text,
        "The keeper tests the light on the first Monday of each month and then he\n\nFig. 3. The lamp in the tower, seen from below.\n\nnotes the time in a book. It is never late.\n\nThe rooms are rented to visitors who like the quiet.\n"
    );
    assert!(repair(&r.text).nothing_to_do);
    // A figure that is named in a sentence is part of it.
    let r = repair(
        "The keeper tests the light every month, as is shown in\nFig. 3 of this book, and then he writes the time into\nhis book.\n",
    );
    assert_eq!(r.counts, BTreeMap::from([(ChangeKind::JoinLines, 2)]));
}

#[test]
fn chinese_lines_are_joined_without_a_space() {
    let text = "山脚下有一家很小的茶馆，每天早上五点\n就开门。第一批客人是准备进山采药的人，\n他们喝一碗热茶。\n\n12\n\n茶馆的房子已经有一百多年了。墙是用石头\n砌的，屋顶盖着黑色的瓦片。\n";
    let r = repair(text);
    assert_eq!(
        r.text,
        "山脚下有一家很小的茶馆，每天早上五点就开门。第一批客人是准备进山采药的人，他们喝一碗热茶。\n\n茶馆的房子已经有一百多年了。墙是用石头砌的，屋顶盖着黑色的瓦片。\n"
    );
    assert_eq!(r.lang, "zh");
}

#[test]
fn the_marks_of_a_format_stay() {
    let raw = "The ferry leaves the small harbour at six in the morn-\ning, long before the first buses arrive.\n";
    let good = "The ferry leaves the small harbour at six in the morning, long before the first buses arrive.\n";
    for (format, marks) in [
        (
            Format::Org,
            "* TODO The ferry :boat:\n:PROPERTIES:\n:ID: 17\n:END:\n\n#+begin_src sh\nls -\nls\n#+end_src\n\n# a comment\n| a | b |\n|---+---|\n\n",
        ),
        (
            Format::Markdown,
            "---\ntitle: The ferry\n---\n\n# The ferry\n\n```sh\nls -\nls\n```\n\n| a | b |\n|---|---|\n\n---\n\n> said by\n> someone\n\n<br>\n\n1. one item that\n   goes on\n2. two\n\n[1]: https://example.org/a\n\n",
        ),
    ] {
        let r = repair_with(&format!("{marks}{raw}"), format, None, &[]);
        assert_eq!(r.text, format!("{marks}{good}"));
        assert_eq!(r.changes.len(), 1, "{:?}", r.changes);
    }
}

#[test]
fn texts_that_cannot_be_repaired() {
    for (text, what) in [
        ("  \n", "empty"),
        ("| ~\n\n17\n\n° = ©\n", "only noise"),
        ("X >\n\n17\n", "only noise"),
        (
            "Das ist ein Text und er ist nicht auf Englisch geschrieben.",
            "not supported",
        ),
    ] {
        let e = Repair::of(text, Format::Plain, Languages::builtin(), None).map(|_| ());
        assert!(e.unwrap_err().to_string().contains(what), "{text}");
    }
    assert!(repair("One good line.").nothing_to_do);
}

/// SC-008: far below two seconds, also in this slower build.
#[test]
fn a_long_text_is_fast() {
    let d = damage(
        &paragraphs(SOURCES[1].1).repeat(30),
        5,
        60,
        Kept::BlankLines,
        true,
    );
    let text: String = d.text.chars().take(100_000).collect();
    assert_eq!(text.chars().count(), 100_000);
    let start = std::time::Instant::now();
    repair(&text);
    assert!(start.elapsed().as_secs() < 10, "{:?}", start.elapsed());
}

// ------------------------------------------------------------------ looks raw (FR-014)

#[test]
fn raw_texts_are_named_and_good_ones_are_not() {
    let raw = |t: &str, f| looks_raw(t, f, Languages::builtin());
    // Two pages or more: a scrap or a page number alone can also be in a good text.
    for (lang, source, widths) in SOURCES {
        let p = paragraphs(source).repeat(2);
        let all = widths
            .iter()
            .flat_map(|w| (1..=6).map(move |seed| (*w, seed)));
        let (mut named, mut n) = (0, 0);
        for (w, seed) in all {
            let d = damage(&p, seed, w, Kept::BlankLines, lang != "zh");
            named += usize::from(raw(&d.text, Format::Plain));
            n += 1;
        }
        println!("{lang}: {named} of {n} look raw");
        assert!(named * 10 >= n * 9, "{lang}: {named} of {n}");
    }
    for (_, source, _) in SOURCES {
        assert!(!raw(source, Format::Plain));
    }
    let core = Path::new(env!("CARGO_MANIFEST_DIR"));
    let set = std::fs::read_to_string(core.join("src/write/eval_write_v1.json")).unwrap();
    let set: serde_json::Value = serde_json::from_str(&set).unwrap();
    let texts = set["texts"].as_array().unwrap();
    assert!(texts.len() > 40);
    for t in texts {
        assert!(
            !raw(t["text"].as_str().unwrap(), Format::Markdown),
            "{}",
            t["id"]
        );
    }
    let root = core.join("../..");
    let docs = std::fs::read_dir(root.join("docs"))
        .unwrap()
        .map(|e| e.unwrap().path());
    for p in docs.chain([root.join("README.md")]) {
        if p.extension().is_some_and(|e| e == "md") {
            let text = std::fs::read_to_string(&p).unwrap();
            assert!(!raw(&text, Format::Markdown), "{}", p.display());
        }
    }
}

/// The repaired text has the paragraphs of the source.
#[test]
fn the_result_can_be_divided() {
    for lang in ["en", "ru", "zh"] {
        let (p, d) = made(lang, Kept::Indents).swap_remove(1);
        let r = repair(&d.text);
        let s = Structure::of(&r.text, Format::Plain, Languages::builtin());
        let n = s.paragraphs.len();
        assert!(n.abs_diff(p.len()) <= 2, "{lang}: {n} of {}", p.len());
    }
}

// ------------------------------------------------------------------ columns

/// Lines that hold two columns are not joined: the sentences would be mixed.
#[test]
fn columns_side_by_side_stay() {
    let columns = "The garden was planted     In winter the paths are\nin the spring by three     covered with snow, and\nfriends of the family.     nobody walks there.\n";
    let r = repair(columns);
    assert_eq!(r.text, columns);
    assert!(r.nothing_to_do);
    let lines: Vec<_> = r.doubtful_lines.iter().map(|d| (d.line, d.kind)).collect();
    assert_eq!(lines, [1, 2, 3].map(|n| (n, Doubt::Columns)));

    // A split word is not looked for across them, and a longer first column goes on below.
    let r = repair(
        "The garden was plan-   In winter the paths\nted in the spring by   are covered.\nthree friends of the\nfamily.\n",
    );
    assert_eq!(
        r.text,
        "The garden was plan-   In winter the paths\nted in the spring by   are covered.\n\nthree friends of the family.\n"
    );

    // The text around them is repaired as before.
    let text = format!("The house stands behind the hill and\nhas a red roof.\n\n{columns}");
    let r = repair(&text);
    assert_eq!(r.counts.get(&ChangeKind::JoinLines), Some(&1), "{r:?}");
    assert!(r.text.ends_with(columns));
}

/// One wide gap, or gaps at different places, are no columns; a table is nothing to doubt.
#[test]
fn wide_gaps_that_are_no_columns() {
    let r = repair(
        "The boat    is painted in spring and it is\nchecked for rust as     well, because the\nsea is hard on it.\n",
    );
    assert_eq!(r.text.lines().count(), 1, "{}", r.text);
    let table = "These are the prices of the shop in the village.\n\nName        Price     Stock\nApples      2.50      140\nPears       3.10      85\nPlums       4.00      12\n";
    let r = repair(table);
    assert_eq!(r.text, table);
    assert!(r.doubtful_lines.is_empty(), "{:?}", r.doubtful_lines);
}
