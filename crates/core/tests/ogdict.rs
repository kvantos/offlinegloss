//! T010: .ogdict round trip and validation (data-model.md §1).

use offlinegloss_core::CoreError;
use offlinegloss_core::dict::EntryBody;
use offlinegloss_core::dict::ogdict::{self, KeyKind, KeySpec, Ogdict, OgdictWriter, Origin};
use offlinegloss_core::test_util::{entry, sense, test_meta, write_dict};
use rusqlite::Connection;

fn sample(path: &std::path::Path) {
    write_dict(
        path,
        test_meta("sample", "Sample", "ru", "en"),
        &[
            (
                entry(
                    "книга",
                    &[],
                    Some("кни́га"),
                    "noun",
                    vec![sense("book", Some(("a", "b")))],
                ),
                vec![KeySpec::form("книгами", Some("instrumental plural"))],
            ),
            (
                offlinegloss_core::dict::Entry {
                    headword: "html".into(),
                    variants: vec!["HTML-variant".into()],
                    pron: None,
                    pos: None,
                    body: EntryBody::Html {
                        content: "<b>bold</b>".into(),
                    },
                },
                vec![],
            ),
            (
                offlinegloss_core::dict::Entry {
                    headword: "图书馆".into(),
                    variants: vec!["圖書館".into()],
                    pron: Some("tú shū guǎn".into()),
                    pos: None,
                    body: EntryBody::Text {
                        content: "plain".into(),
                    },
                },
                vec![KeySpec::pinyin("tu2 shu1 guan3")],
            ),
        ],
    )
    .unwrap();
}

#[test]
fn round_trip_all_body_formats_and_key_kinds() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sample.ogdict");
    sample(&path);

    let meta = ogdict::validate(&path).unwrap();
    assert_eq!(meta.id, "sample");
    assert_eq!(meta.entry_count, 3);
    assert_eq!(meta.origin, Origin::Catalog);
    assert_eq!(meta.source_langs, vec!["ru"]);

    let d = Ogdict::open(&path).unwrap();
    let hits = d.find("книгами", &[KeyKind::Form]).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].form.as_deref(), Some("книгами"));
    assert_eq!(hits[0].form_tags.as_deref(), Some("instrumental plural"));
    let book = d.entry(hits[0].entry_id).unwrap();
    assert_eq!(book.headword, "книга");
    assert!(matches!(book.body, EntryBody::Structured { .. }));

    let v = d.find("html-variant", &[KeyKind::Variant]).unwrap();
    let html = d.entry(v[0].entry_id).unwrap();
    assert_eq!(
        html.body,
        EntryBody::Html {
            content: "<b>bold</b>".into()
        }
    );
    assert_eq!(html.variants, vec!["HTML-variant"]);

    let p = d.find("tushuguan", &[KeyKind::Pinyin]).unwrap();
    let lib = d.entry(p[0].entry_id).unwrap();
    assert_eq!(
        lib.body,
        EntryBody::Text {
            content: "plain".into()
        }
    );
    assert_eq!(d.find("圖書館", &[KeyKind::Variant]).unwrap().len(), 1);
}

fn tamper(path: &std::path::Path, sql: &str) {
    Connection::open(path).unwrap().execute_batch(sql).unwrap();
}

fn assert_invalid(path: &std::path::Path, needle: &str) {
    match ogdict::validate(path) {
        Err(CoreError::InvalidData { reason, .. }) => assert!(reason.contains(needle), "{reason}"),
        other => panic!("expected InvalidData containing '{needle}', got {other:?}"),
    }
}

#[test]
fn rejects_unknown_format_version() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("d.ogdict");
    sample(&path);
    tamper(
        &path,
        "UPDATE meta SET value = '2' WHERE key = 'format_version'",
    );
    assert_invalid(&path, "format_version");
}

#[test]
fn rejects_missing_required_meta() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("d.ogdict");
    sample(&path);
    tamper(&path, "DELETE FROM meta WHERE key = 'name'");
    assert_invalid(&path, "name");
}

#[test]
fn rejects_catalog_dict_without_license() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("d.ogdict");
    sample(&path);
    tamper(&path, "DELETE FROM meta WHERE key = 'license'");
    assert_invalid(&path, "license");
}

#[test]
fn rejects_entry_count_mismatch() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("d.ogdict");
    sample(&path);
    tamper(
        &path,
        "UPDATE meta SET value = '99' WHERE key = 'entry_count'",
    );
    assert_invalid(&path, "entry_count");
}

#[test]
fn rejects_bad_id() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("d.ogdict");
    sample(&path);
    tamper(&path, "UPDATE meta SET value = 'Bad_Id' WHERE key = 'id'");
    assert_invalid(&path, "id");
}

#[test]
fn rejects_non_sqlite_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("junk.ogdict");
    std::fs::write(&path, b"this is not a database").unwrap();
    assert!(matches!(
        ogdict::validate(&path),
        Err(CoreError::InvalidData { .. })
    ));
}

#[test]
fn writer_refuses_bad_meta_and_existing_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("d.ogdict");
    let w = OgdictWriter::create(&path).unwrap();
    let mut m = test_meta("ok-id", "", "ru", "en");
    m.name = " ".into();
    assert!(matches!(w.finish(m), Err(CoreError::InvalidData { .. })));
    assert!(matches!(
        OgdictWriter::create(&path),
        Err(CoreError::Conflict(_))
    ));
}

// 009 T004: thesaurus additions (specs/009-phrase-finder data-model.md §3 Sense.synonyms,
// §3 Meta.kind).

#[test]
fn synonyms_and_kind_round_trip() {
    use offlinegloss_core::dict::ogdict::DictKind;
    use offlinegloss_core::test_util::thes_sense;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("thes.ogdict");
    let mut meta = test_meta("thes", "Thes", "en", "en");
    meta.kind = DictKind::Thesaurus;
    let s = thes_sense(
        "Give assistance.",
        None,
        &["assist", "give a hand:informal", "succour:dated"],
    );
    write_dict(
        &path,
        meta,
        &[(entry("help", &[], None, "verb", vec![s.clone()]), vec![])],
    )
    .unwrap();

    let meta = ogdict::validate(&path).unwrap();
    assert_eq!(meta.kind, DictKind::Thesaurus);
    let d = Ogdict::open(&path).unwrap();
    let hit = &d.find("help", &[KeyKind::Headword]).unwrap()[0];
    let EntryBody::Structured { senses, .. } = d.entry(hit.entry_id).unwrap().body else {
        panic!("structured body expected");
    };
    assert_eq!(senses, vec![s]);
    assert_eq!(senses[0].synonyms[1].r.as_deref(), Some("informal"));
    assert_eq!(senses[0].synonyms[2].l, vec!["dated".to_string()]);
}

#[test]
fn dictionaries_keep_their_old_bytes() {
    use offlinegloss_core::dict::ogdict::DictKind;

    // No `kind` meta row and no `synonyms` key: files of older builds and new dictionary
    // builds stay identical (dictbuild reproducibility, FR-017 of 001).
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sample.ogdict");
    sample(&path);
    let conn = Connection::open(&path).unwrap();
    let kind: Option<String> = conn
        .query_row("SELECT value FROM meta WHERE key = 'kind'", [], |r| {
            r.get(0)
        })
        .ok();
    assert_eq!(kind, None);
    let body: String = conn
        .query_row(
            "SELECT body FROM entries WHERE headword = 'книга'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(!body.contains("synonyms"), "{body}");
    drop(conn);
    assert_eq!(ogdict::validate(&path).unwrap().kind, DictKind::Dictionary);
}

#[test]
fn unknown_kind_reads_as_other() {
    use offlinegloss_core::dict::ogdict::DictKind;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sample.ogdict");
    sample(&path);
    Connection::open(&path)
        .unwrap()
        .execute(
            "INSERT INTO meta (key, value) VALUES ('kind', 'corpus')",
            [],
        )
        .unwrap();
    assert_eq!(ogdict::validate(&path).unwrap().kind, DictKind::Other);
}
