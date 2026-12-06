//! Fixture dictionaries for tests (feature `test-util`). All content is written
//! here by hand; no third-party dictionary data is committed.

use std::path::Path;

use crate::Result;
use crate::cancel::CancelFlag;
use crate::dict::activate::activate;
use crate::dict::catalog::{CATALOG_FORMAT, Catalog, CatalogItem};
use crate::dict::install::sha256_file;
use crate::dict::ogdict::{KeySpec, MetaInput, OgdictWriter, Origin};
use crate::dict::{Entry, EntryBody, Example, Sense};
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
