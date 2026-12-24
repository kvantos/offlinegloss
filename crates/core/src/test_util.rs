//! Fixture dictionaries for tests (feature `test-util`). All content is written
//! here by hand; no third-party dictionary data is committed.

use std::path::Path;

use crate::Result;
use crate::cancel::CancelFlag;
use crate::dict::activate::activate;
use crate::dict::catalog::{CATALOG_FORMAT, Catalog, CatalogItem};
use crate::dict::install::sha256_file;
use crate::dict::ogdict::{DictKind, KeySpec, MetaInput, OgdictWriter, Origin};
use crate::dict::{Entry, EntryBody, Example, Sense, Synonym};
use crate::lang::Lang;
use crate::paths::Paths;
use crate::userdata::db::UserDb;

/// A temporary data directory with an initialized layout.
pub struct TestData {
    pub dir: tempfile::TempDir,
    pub paths: Paths,
}

impl TestData {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().expect("create temp dir");
        let paths = Paths::at(dir.path().join("data"));
        paths.ensure().expect("create data layout");
        Self { dir, paths }
    }

    pub fn db(&self) -> UserDb {
        UserDb::open(&self.paths.user_db()).expect("open user.db")
    }

    /// TestData with the three standard fixtures installed, in the order
    /// zh-en, ru-en, en.
    pub fn with_fixtures() -> Self {
        let t = Self::new();
        install_all_fixtures(&t.paths).expect("install fixtures");
        t
    }
}

impl Default for TestData {
    fn default() -> Self {
        Self::new()
    }
}

/// A sense with a gloss and optional example `(text, translation)`.
pub fn sense(gloss: &str, example: Option<(&str, &str)>) -> Sense {
    Sense {
        gloss: gloss.into(),
        tags: vec![],
        synonyms: vec![],
        examples: example
            .map(|(t, tr)| {
                vec![Example {
                    text: t.into(),
                    translation: Some(tr.into()),
                }]
            })
            .unwrap_or_default(),
    }
}

/// A structured entry.
pub fn entry(
    headword: &str,
    variants: &[&str],
    pron: Option<&str>,
    pos: &str,
    senses: Vec<Sense>,
) -> Entry {
    Entry {
        headword: headword.into(),
        variants: variants.iter().map(|v| v.to_string()).collect(),
        pron: pron.map(str::to_owned),
        pos: Some(pos.into()),
        body: EntryBody::Structured {
            senses,
            notes: None,
        },
    }
}

/// Metadata for a catalog-style test dictionary.
pub fn test_meta(id: &str, name: &str, src: &str, tgt: &str) -> MetaInput {
    MetaInput {
        id: id.into(),
        name: name.into(),
        version: "2026.12.01".into(),
        source_langs: vec![src.into()],
        target_langs: vec![tgt.into()],
        origin: Origin::Catalog,
        license: Some("CC BY-SA 4.0".into()),
        attribution: Some("OfflineGloss test fixture".into()),
        source_url: Some("https://example.invalid/fixture".into()),
        built_at: "2026-12-01".into(),
        kind: DictKind::Dictionary,
    }
}

/// Writes a dictionary file at `path`.
pub fn write_dict(path: &Path, meta: MetaInput, entries: &[(Entry, Vec<KeySpec>)]) -> Result<()> {
    let mut w = OgdictWriter::create(path)?;
    for (e, keys) in entries {
        w.add_entry(e, keys)?;
    }
    w.finish(meta)?;
    Ok(())
}

/// Writes `entries` to a temporary file and activates it into `paths`.
pub fn install_dict(
    paths: &Paths,
    meta: MetaInput,
    entries: &[(Entry, Vec<KeySpec>)],
) -> Result<()> {
    let db = UserDb::open(&paths.user_db())?;
    let tmp = paths.partial_dir().join(format!("{}.ogdict.tmp", meta.id));
    let _ = std::fs::remove_file(&tmp);
    write_dict(&tmp, meta, entries)?;
    activate(&db, paths, &tmp, None, false, &CancelFlag::new())?;
    Ok(())
}

fn zh(
    hw: &str,
    trad: &str,
    pinyin_marks: &str,
    pinyin_num: &str,
    pos: &str,
    gloss: &str,
) -> (Entry, Vec<KeySpec>) {
    let variants: Vec<&str> = if trad != hw { vec![trad] } else { vec![] };
    (
        entry(
            hw,
            &variants,
            Some(pinyin_marks),
            pos,
            vec![sense(gloss, None)],
        ),
        vec![KeySpec::pinyin(pinyin_num)],
    )
}

/// `test-zh-en`: Chinese → English with traditional variants and pinyin.
pub fn fixture_zh_en(paths: &Paths) -> Result<()> {
    install_dict(
        paths,
        test_meta("test-zh-en", "Test Chinese–English", "zh", "en"),
        &[
            zh(
                "图书馆",
                "圖書館",
                "tú shū guǎn",
                "tu2 shu1 guan3",
                "noun",
                "library",
            ),
            zh(
                "图书",
                "圖書",
                "tú shū",
                "tu2 shu1",
                "noun",
                "books (in general)",
            ),
            zh(
                "图书馆员",
                "圖書館員",
                "tú shū guǎn yuán",
                "tu2 shu1 guan3 yuan2",
                "noun",
                "librarian",
            ),
            zh("书", "書", "shū", "shu1", "noun", "book"),
            zh("谈", "談", "tán", "tan2", "verb", "to talk; to chat"),
            zh("绿", "綠", "lǜ", "lu:4", "adj", "green"),
        ],
    )
}

fn ru(
    hw: &str,
    stressed: &str,
    pos: &str,
    s: Sense,
    forms: &[(&str, &str)],
) -> (Entry, Vec<KeySpec>) {
    (
        entry(hw, &[], Some(stressed), pos, vec![s]),
        forms
            .iter()
            .map(|(f, t)| KeySpec::form(*f, Some(t)))
            .collect(),
    )
}

/// `test-ru-en`: Russian → English with inflected forms.
pub fn fixture_ru_en(paths: &Paths) -> Result<()> {
    install_dict(
        paths,
        test_meta("test-ru-en", "Test Russian–English", "ru", "en"),
        &[
            ru(
                "книга",
                "кни́га",
                "noun",
                sense("book", Some(("Я читаю книгу.", "I am reading a book."))),
                &[
                    ("книгами", "instrumental plural"),
                    ("книгу", "accusative singular"),
                    ("книги", "genitive singular"),
                    ("книги", "nominative plural"),
                ],
            ),
            ru(
                "ёлка",
                "ёлка",
                "noun",
                sense("fir tree; Christmas tree", None),
                &[("ёлки", "genitive singular")],
            ),
            ru(
                "сталь",
                "ста́ль",
                "noun",
                sense("steel", None),
                &[("стали", "genitive singular")],
            ),
            ru(
                "стать",
                "ста́ть",
                "verb",
                sense("to become", None),
                &[("стали", "past plural")],
            ),
            ru(
                "библиотека",
                "библиоте́ка",
                "noun",
                sense("library", None),
                &[],
            ),
            ru(
                "библиотекарь",
                "библиоте́карь",
                "noun",
                sense("librarian", None),
                &[],
            ),
            ru(
                "библиотечный",
                "библиоте́чный",
                "adj",
                sense("library (attributive)", None),
                &[],
            ),
            ru(
                "книжка",
                "кни́жка",
                "noun",
                sense("small book; booklet", None),
                &[],
            ),
        ],
    )
}

/// `test-en`: English monolingual.
pub fn fixture_en(paths: &Paths) -> Result<()> {
    let e = |hw: &str, pos: &str, gloss: &str| {
        (entry(hw, &[], None, pos, vec![sense(gloss, None)]), vec![])
    };
    install_dict(
        paths,
        test_meta("test-en", "Test English", "en", "en"),
        &[
            e("book", "noun", "A written work published as printed pages."),
            e(
                "library",
                "noun",
                "A collection of books available for reading or borrowing.",
            ),
            e("tan", "adj", "Of a light brown colour."),
            e(
                "résumé",
                "noun",
                "A summary of a person's education and work experience.",
            ),
        ],
    )
}

/// A thesaurus sense: definition, optional example and synonyms given as `word`,
/// `word:informal`, `word:formal`, `word:dated` or `word:offensive`.
pub fn thes_sense(gloss: &str, example: Option<&str>, synonyms: &[&str]) -> Sense {
    Sense {
        gloss: gloss.into(),
        tags: vec![],
        examples: example
            .map(|t| {
                vec![Example {
                    text: t.into(),
                    translation: None,
                }]
            })
            .unwrap_or_default(),
        synonyms: synonyms
            .iter()
            .map(|s| {
                let (w, mark) = s.split_once(':').unwrap_or((s, ""));
                let (r, l) = match mark {
                    "informal" | "formal" => (Some(mark.to_owned()), vec![]),
                    "" => (None, vec![]),
                    other => (None, vec![other.to_owned()]),
                };
                Synonym { w: w.into(), r, l }
            })
            .collect(),
    }
}

/// `test-thesaurus-en`: a small English thesaurus (specs/009-phrase-finder data-model.md
/// §3), written by hand in the shape `dictbuild` produces from Open English WordNet.
pub fn fixture_thesaurus_en(paths: &Paths) -> Result<()> {
    let e = |hw: &str, pos: &str, senses: Vec<Sense>, forms: &[&str]| {
        (
            entry(hw, &[], None, pos, senses),
            forms
                .iter()
                .map(|f| KeySpec::form(*f, None))
                .collect::<Vec<_>>(),
        )
    };
    let mut meta = test_meta("test-thesaurus-en", "Test synonyms (English)", "en", "en");
    meta.kind = DictKind::Thesaurus;
    install_dict(
        paths,
        meta,
        &[
            e(
                "issue",
                "noun",
                vec![
                    thes_sense(
                        "An important question that is in dispute and must be settled.",
                        Some("The issue of the budget came up again."),
                        &["matter", "subject", "topic", "issue"],
                    ),
                    thes_sense(
                        "The act of providing an item for general use.",
                        None,
                        &["issuance", "issuing"],
                    ),
                    thes_sense("A sense without other words.", None, &[]),
                    thes_sense("One copy of a magazine.", None, &["number", "edition"]),
                    thes_sense(
                        "Children of a parent.",
                        None,
                        &["offspring", "progeny:formal"],
                    ),
                    thes_sense("A way out.", None, &["outlet", "exit"]),
                    thes_sense("The result of an action.", None, &["outcome", "upshot"]),
                ],
                &["issues"],
            ),
            e(
                "issue",
                "verb",
                vec![thes_sense(
                    "Prepare and make available for public distribution or sale.",
                    None,
                    &["publish", "bring out", "put out", "release"],
                )],
                &["issues", "issued", "issuing"],
            ),
            // WordNet has "improved" as an adjective without other words.
            e(
                "improved",
                "adj",
                vec![thes_sense("Made better.", None, &[])],
                &[],
            ),
            e(
                "improve",
                "verb",
                vec![thes_sense("To make better.", None, &["better", "enhance"])],
                &["improved", "improves"],
            ),
            e(
                "however",
                "adv",
                vec![thes_sense(
                    "Despite anything to the contrary.",
                    None,
                    &["nevertheless", "nonetheless", "yet"],
                )],
                &[],
            ),
            e(
                "look into",
                "verb",
                vec![thes_sense(
                    "Investigate.",
                    None,
                    &["investigate", "examine"],
                )],
                &["looked into", "looking into"],
            ),
            e(
                "look",
                "verb",
                vec![thes_sense("Use the eyes.", None, &["see", "watch"])],
                &["looked"],
            ),
            e(
                "help",
                "verb",
                vec![thes_sense(
                    "Give assistance.",
                    None,
                    &["succour:dated", "give a hand:informal", "assist", "aid"],
                )],
                &["helped", "helps"],
            ),
            e(
                "help",
                "noun",
                vec![thes_sense(
                    "The activity of helping.",
                    None,
                    &["aid", "assistance"],
                )],
                &[],
            ),
            e(
                "address",
                "verb",
                vec![
                    thes_sense(
                        "Deal with a problem.",
                        None,
                        &["tackle", "handle", "take on"],
                    ),
                    thes_sense("Speak to someone.", None, &["speak to", "talk to"]),
                ],
                &["addressed"],
            ),
            e(
                "address",
                "noun",
                vec![thes_sense(
                    "Where someone lives.",
                    None,
                    &["residence", "home"],
                )],
                &[],
            ),
            e(
                "idiot",
                "noun",
                vec![thes_sense(
                    "A foolish person.",
                    None,
                    &[
                        "dolt:offensive",
                        "dimwit:informal",
                        "fool",
                        "nincompoop:dated",
                    ],
                )],
                &["idiots"],
            ),
        ],
    )
}

/// `test-en-idioms`: an English dictionary with idioms, phrasal verbs and sayings, tagged
/// as Wiktionary tags them, for confirming model results (009 research R5).
pub fn fixture_en_idioms(paths: &Paths) -> Result<()> {
    let several = |hw: &str, glosses: &[(&str, &str)]| {
        let senses = glosses
            .iter()
            .map(|(gloss, tag)| Sense {
                tags: vec![tag.to_string()],
                ..sense(gloss, None)
            })
            .collect();
        (entry(hw, &[], None, "verb", senses), vec![])
    };
    let e = |hw: &str, pos: &str, tags: &[&str]| {
        let s = Sense {
            tags: tags.iter().map(|t| t.to_string()).collect(),
            ..sense("A meaning.", None)
        };
        (entry(hw, &[], None, pos, vec![s]), vec![])
    };
    install_dict(
        paths,
        test_meta("test-en-idioms", "Test English idioms", "en", "en"),
        &[
            e("see eye to eye", "verb", &["idiomatic"]),
            e("from scratch", "prep_phrase", &["idiomatic"]),
            e("square one", "noun", &["idiomatic"]),
            e("turn down", "verb", &["transitive"]),
            e("put off", "verb", &["transitive"]),
            e("deal with", "verb", &[]),
            e("slip up", "verb", &["idiomatic", "informal"]),
            e("mess up", "verb", &["slang"]),
            e(
                "work one's fingers to the bone",
                "verb",
                &["idiomatic", "informal"],
            ),
            e("no pain, no gain", "phrase", &[]),
            e("beat around the bush", "verb", &["idiomatic"]),
            e("go back to the drawing board", "verb", &["idiomatic"]),
            e("reboot", "verb", &[]),
            e("keep an eye on", "verb", &["idiomatic"]),
            // Listed, but not sayings, and a one-word entry (009 checks on real answers).
            e("busy as a bee", "adj", &[]),
            e("start afresh", "verb", &[]),
            e("swamped", "adj", &["informal"]),
            // More than one meaning (009 follow-up 3).
            several(
                "take away",
                &[
                    (
                        "To remove something and put it in a different place.",
                        "transitive",
                    ),
                    ("To subtract or diminish something.", "transitive"),
                    ("To lead someone to another life.", "obsolete"),
                    (
                        "Used other than figuratively or idiomatically: see take, away.",
                        "",
                    ),
                    (
                        "To learn or understand the main point of an event.",
                        "idiomatic",
                    ),
                ],
            ),
        ],
    )
}

/// Installs the phrase finder fixtures: the thesaurus and the idiom dictionary.
pub fn install_phrase_fixtures(paths: &Paths) -> Result<()> {
    paths.ensure()?;
    fixture_thesaurus_en(paths)?;
    fixture_en_idioms(paths)
}

/// Installs zh-en, ru-en and en fixtures in that order.
pub fn install_all_fixtures(paths: &Paths) -> Result<()> {
    paths.ensure()?;
    fixture_zh_en(paths)?;
    fixture_ru_en(paths)?;
    fixture_en(paths)
}

/// Builds a small zh-en dictionary with the given `id`/`version`, compresses
/// it to `<dir>/<id>-<version>.ogdict.zst` and returns its catalog item with
/// `url = <base_url>/<file name>`.
pub fn publish_fixture(dir: &Path, base_url: &str, id: &str, version: &str) -> CatalogItem {
    let mut meta = test_meta(id, &format!("Fixture {id}"), "zh", "en");
    meta.version = version.into();
    let entries = [
        zh(
            "图书馆",
            "圖書館",
            "tú shū guǎn",
            "tu2 shu1 guan3",
            "noun",
            "library",
        ),
        zh("书", "書", "shū", "shu1", "noun", "book"),
    ];
    let raw = dir.join(format!("{id}-{version}.ogdict"));
    let _ = std::fs::remove_file(&raw);
    write_dict(&raw, meta, &entries).expect("write fixture dictionary");
    let file_name = format!("{id}-{version}.ogdict.zst");
    let zst = dir.join(&file_name);
    let compressed = ruzstd::encoding::compress_to_vec(
        std::fs::File::open(&raw).expect("open fixture"),
        ruzstd::encoding::CompressionLevel::Fastest,
    );
    std::fs::write(&zst, &compressed).expect("write fixture zst");
    let installed_size = std::fs::metadata(&raw).expect("stat").len();
    std::fs::remove_file(&raw).expect("remove raw fixture");
    CatalogItem {
        id: id.into(),
        kind: DictKind::Dictionary,
        name: format!("Fixture {id}"),
        version: version.into(),
        source_langs: vec![Lang::Zh],
        target_langs: vec![Lang::En],
        entries: entries.len() as u64,
        download_size: compressed.len() as u64,
        installed_size,
        sha256: sha256_file(&zst, &CancelFlag::new()).expect("hash fixture"),
        url: format!("{}/{file_name}", base_url.trim_end_matches('/')),
        license: "CC BY-SA 4.0".into(),
        attribution: "OfflineGloss test fixture".into(),
        source_url: "https://example.invalid/fixture".into(),
        description: None,
    }
}

/// A catalog document for `items`.
pub fn catalog_json(items: &[CatalogItem]) -> String {
    serde_json::to_string_pretty(&Catalog {
        format: CATALOG_FORMAT,
        generated_at: "2026-12-01T00:00:00Z".into(),
        dictionaries: items.to_vec(),
    })
    .expect("catalog serializes")
}

/// One StarDict article field: type byte and raw data.
pub type SdField = (u8, Vec<u8>);

/// A StarDict dictionary to write with [`write_stardict`]. Articles are lists
/// of `(type, bytes)` fields (`b'h'` HTML, `b'm'` text, `b't'` phonetic, …).
#[derive(Debug, Clone)]
pub struct StardictSpec {
    pub bookname: String,
    /// `3.0.0` with `idxoffsetbits=64` instead of `2.4.2` with 32-bit offsets.
    pub offsets64: bool,
    pub same_type: Option<String>,
    /// Write `.dict.dz` (gzip, dictzip-compatible) instead of `.dict`.
    pub dz: bool,
    pub articles: Vec<(String, Vec<SdField>)>,
    /// `(synonym, index into articles)`; written to `.syn` if not empty.
    pub synonyms: Vec<(String, u32)>,
    pub author: Option<String>,
    pub website: Option<String>,
}

impl StardictSpec {
    /// Russian → English with HTML articles, `sametypesequence=h`, a synonym.
    pub fn html() -> Self {
        let h = |s: &str| vec![(b'h', s.as_bytes().to_vec())];
        StardictSpec {
            bookname: "Test StarDict Russian-English".into(),
            offsets64: false,
            same_type: Some("h".into()),
            dz: false,
            articles: vec![
                (
                    "библиотека".into(),
                    h("<b>библиотека</b> <i>ж.</i><br>library"),
                ),
                (
                    "книга".into(),
                    h("<b>книга</b> <i>ж.</i><br>1) book<br>2) <a href=\"bword://том\">volume</a>"),
                ),
                ("том".into(), h("<b>том</b> <i>м.</i><br>volume")),
            ],
            synonyms: vec![("книжица".into(), 1)],
            author: Some("OfflineGloss test fixture".into()),
            website: Some("https://example.invalid/stardict".into()),
        }
    }

    /// English monolingual, plain text (`m`) articles without
    /// `sametypesequence`, one picture-only article that must be skipped.
    pub fn text() -> Self {
        let m = |s: &str| vec![(b'm', s.as_bytes().to_vec())];
        StardictSpec {
            bookname: "Test StarDict Plain".into(),
            offsets64: false,
            same_type: None,
            dz: false,
            articles: vec![
                ("apple".into(), m("A round fruit.\nIt grows on trees.")),
                ("logo".into(), vec![(b'P', vec![0x89, b'P', b'N', b'G'])]),
                (
                    "zebra".into(),
                    vec![
                        (b't', b"zi:bra".to_vec()),
                        (b'm', b"A striped animal.".to_vec()),
                    ],
                ),
            ],
            synonyms: vec![],
            author: None,
            website: None,
        }
    }
}

/// Writes `<dir>/<stem>.ifo/.idx/.dict[.dz][/.syn]` and returns the `.ifo` path.
pub fn write_stardict(dir: &Path, stem: &str, spec: &StardictSpec) -> std::path::PathBuf {
    use std::io::Write;
    let encode = |fields: &[SdField]| -> Vec<u8> {
        let mut out = Vec::new();
        for (i, (t, data)) in fields.iter().enumerate() {
            let last = i + 1 == fields.len();
            if spec.same_type.is_none() {
                out.push(*t);
            } else if last {
                out.extend_from_slice(data);
                continue;
            }
            if t.is_ascii_uppercase() {
                out.extend_from_slice(&(data.len() as u32).to_be_bytes());
                out.extend_from_slice(data);
            } else {
                out.extend_from_slice(data);
                out.push(0);
            }
        }
        out
    };
    let (mut dict, mut idx) = (Vec::new(), Vec::new());
    for (word, fields) in &spec.articles {
        let data = encode(fields);
        idx.extend_from_slice(word.as_bytes());
        idx.push(0);
        if spec.offsets64 {
            idx.extend_from_slice(&(dict.len() as u64).to_be_bytes());
        } else {
            idx.extend_from_slice(&(dict.len() as u32).to_be_bytes());
        }
        idx.extend_from_slice(&(data.len() as u32).to_be_bytes());
        dict.extend_from_slice(&data);
    }
    let base = dir.join(stem);
    let with = |ext: &str| base.with_extension(ext);
    // Rewriting a fixture must not leave files of an earlier variant behind.
    for ext in ["syn", "dict", "dict.dz"] {
        let _ = std::fs::remove_file(with(ext));
    }
    let mut ifo = format!(
        "StarDict's dict ifo file\nversion={}\nbookname={}\nwordcount={}\nidxfilesize={}\n",
        if spec.offsets64 { "3.0.0" } else { "2.4.2" },
        spec.bookname,
        spec.articles.len(),
        idx.len()
    );
    if spec.offsets64 {
        ifo.push_str("idxoffsetbits=64\n");
    }
    if let Some(s) = &spec.same_type {
        ifo.push_str(&format!("sametypesequence={s}\n"));
    }
    if let Some(a) = &spec.author {
        ifo.push_str(&format!("author={a}\n"));
    }
    if let Some(w) = &spec.website {
        ifo.push_str(&format!("website={w}\n"));
    }
    if !spec.synonyms.is_empty() {
        ifo.push_str(&format!("synwordcount={}\n", spec.synonyms.len()));
        let mut syn = Vec::new();
        for (w, i) in &spec.synonyms {
            syn.extend_from_slice(w.as_bytes());
            syn.push(0);
            syn.extend_from_slice(&i.to_be_bytes());
        }
        std::fs::write(with("syn"), syn).expect("write .syn");
    }
    std::fs::write(with("ifo"), ifo).expect("write .ifo");
    std::fs::write(with("idx"), idx).expect("write .idx");
    if spec.dz {
        let mut gz = flate2::write::GzEncoder::new(
            std::fs::File::create(with("dict.dz")).expect("create .dict.dz"),
            flate2::Compression::default(),
        );
        gz.write_all(&dict).expect("write .dict.dz");
        gz.finish().expect("finish .dict.dz");
    } else {
        std::fs::write(with("dict"), dict).expect("write .dict");
    }
    with("ifo")
}

pub mod llm;
