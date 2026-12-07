//! T049: StarDict parsing and import (spec US3 scenarios 1, 3; research.md R5).

use std::fs;

use offlinegloss_core::CoreError;
use offlinegloss_core::cancel::CancelFlag;
use offlinegloss_core::dict::lookup::lookup;
use offlinegloss_core::dict::registry::{self, open_enabled};
use offlinegloss_core::dict::stardict::{ImportOptions, ImportReport, import};
use offlinegloss_core::dict::{EntryBody, LookupQuery, MatchKind};
use offlinegloss_core::test_util::{StardictSpec, TestData, write_stardict};

fn run_import(
    t: &TestData,
    spec: &StardictSpec,
    opts: &ImportOptions,
) -> Result<ImportReport, CoreError> {
    let src = t.dir.path().join("src");
    fs::create_dir_all(&src).unwrap();
    let ifo = write_stardict(&src, "dict", spec);
    import(&t.db(), &t.paths, &ifo, opts, &CancelFlag::new())
}

fn hit_body(t: &TestData, q: &str) -> Option<(EntryBody, MatchKind)> {
    let d = open_enabled(&t.db(), &t.paths, &[]).unwrap();
    let r = lookup(&d, &LookupQuery::new(q)).unwrap();
    r.hits.into_iter().next().map(|h| (h.entry.body, h.matched))
}

fn partial_is_empty(t: &TestData) -> bool {
    fs::read_dir(t.paths.partial_dir())
        .unwrap()
        .next()
        .is_none()
}

#[test]
fn all_variants_import() {
    let variants: Vec<(&str, StardictSpec)> = vec![
        ("html 2.4.2", StardictSpec::html()),
        (
            "html 3.0.0/64",
            StardictSpec {
                offsets64: true,
                ..StardictSpec::html()
            },
        ),
        (
            "html dz",
            StardictSpec {
                dz: true,
                ..StardictSpec::html()
            },
        ),
        (
            "html no sametypesequence",
            StardictSpec {
                same_type: None,
                ..StardictSpec::html()
            },
        ),
    ];
    for (name, spec) in variants {
        let t = TestData::new();
        let r = run_import(&t, &spec, &ImportOptions::default())
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!((r.imported, r.skipped, r.synonyms), (3, 0, 1), "{name}");
        assert_eq!(r.meta.id, "test-stardict-russian-english", "{name}");
        assert_eq!(r.meta.name, "Test StarDict Russian-English");
        assert_eq!(r.meta.origin.as_str(), "stardict");
        assert_eq!(r.meta.entry_count, 3);
        assert!(r.meta.version.starts_with("imported-"));
        assert_eq!(r.meta.source_langs, ["und"]);
        assert_eq!(
            r.meta.attribution.as_deref(),
            Some("OfflineGloss test fixture")
        );
        let (body, _) = hit_body(&t, "книга").unwrap_or_else(|| panic!("{name}: no hit"));
        assert!(
            matches!(body, EntryBody::Html { ref content } if content.contains("1) book")),
            "{name}: {body:?}"
        );
        let (_, matched) = hit_body(&t, "книжица").expect("synonym is a key");
        assert_eq!(matched, MatchKind::Variant, "{name}");
        assert!(partial_is_empty(&t), "{name}");
    }
}

#[test]
fn text_articles_and_skipped_types() {
    let t = TestData::new();
    let r = run_import(&t, &StardictSpec::text(), &ImportOptions::default()).unwrap();
    assert_eq!((r.imported, r.skipped), (2, 1));
    let (body, _) = hit_body(&t, "apple").unwrap();
    assert_eq!(
        body,
        EntryBody::Text {
            content: "A round fruit.\nIt grows on trees.".into()
        }
    );
    let d = open_enabled(&t.db(), &t.paths, &[]).unwrap();
    let z = lookup(&d, &LookupQuery::new("zebra")).unwrap();
    assert_eq!(z.hits[0].entry.pron.as_deref(), Some("zi:bra"));
    assert!(hit_body(&t, "logo").is_none());
}

#[test]
fn id_override_and_validation() {
    let t = TestData::new();
    let opts = ImportOptions {
        id: Some("my-dict".into()),
        ..Default::default()
    };
    assert_eq!(
        run_import(&t, &StardictSpec::html(), &opts)
            .unwrap()
            .meta
            .id,
        "my-dict"
    );
    let bad = ImportOptions {
        id: Some("Bad Id".into()),
        ..Default::default()
    };
    assert!(matches!(
        run_import(&t, &StardictSpec::html(), &bad),
        Err(CoreError::InvalidInput(_))
    ));
}

#[test]
fn duplicate_needs_replace() {
    let t = TestData::new();
    run_import(&t, &StardictSpec::html(), &ImportOptions::default()).unwrap();
    let err = run_import(&t, &StardictSpec::html(), &ImportOptions::default()).unwrap_err();
    assert!(matches!(err, CoreError::Conflict(_)), "{err:?}");
    assert!(partial_is_empty(&t));
    let mut spec = StardictSpec::html();
    spec.articles.truncate(2);
    let r = run_import(
        &t,
        &spec,
        &ImportOptions {
            replace: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(r.meta.entry_count, 2);
    assert_eq!(
        registry::list(&t.db(), &t.paths)
            .unwrap()
            .dictionaries
            .len(),
        1
    );
}

fn expect_invalid_naming(t: &TestData, result: Result<ImportReport, CoreError>, file: &str) {
    match result {
        Err(CoreError::InvalidData { path, reason }) => {
            assert!(path.to_string_lossy().ends_with(file), "{path:?}: {reason}")
        }
        other => panic!("expected InvalidData for {file}, got {other:?}"),
    }
    assert!(!registry::exists(&t.db(), "test-stardict-russian-english").unwrap());
    assert!(partial_is_empty(t));
}

#[test]
fn missing_or_corrupt_files_name_the_file() {
    let src_of = |t: &TestData| t.dir.path().join("src");
    let import_again = |t: &TestData| {
        import(
            &t.db(),
            &t.paths,
            &src_of(t).join("dict.ifo"),
            &ImportOptions::default(),
            &CancelFlag::new(),
        )
    };

    let t = TestData::new();
    let ifo = write_stardict(
        &{
            fs::create_dir_all(src_of(&t)).unwrap();
            src_of(&t)
        },
        "dict",
        &StardictSpec::html(),
    );
    fs::remove_file(ifo.with_extension("idx")).unwrap();
    expect_invalid_naming(&t, import_again(&t), "dict.idx");

    let t = TestData::new();
    fs::create_dir_all(src_of(&t)).unwrap();
    let ifo = write_stardict(&src_of(&t), "dict", &StardictSpec::html());
    let dict = ifo.with_extension("dict");
    let len = fs::metadata(&dict).unwrap().len();
    fs::OpenOptions::new()
        .write(true)
        .open(&dict)
        .unwrap()
        .set_len(len - 10)
        .unwrap();
    expect_invalid_naming(&t, import_again(&t), "dict.dict");

    let t = TestData::new();
    fs::create_dir_all(src_of(&t)).unwrap();
    let ifo = write_stardict(&src_of(&t), "dict", &StardictSpec::html());
    fs::remove_file(ifo.with_extension("dict")).unwrap();
    expect_invalid_naming(&t, import_again(&t), "dict.dict");

    let t = TestData::new();
    fs::create_dir_all(src_of(&t)).unwrap();
    let ifo = write_stardict(&src_of(&t), "dict", &StardictSpec::html());
    let text = fs::read_to_string(&ifo)
        .unwrap()
        .replace("wordcount=3", "wordcount=4");
    fs::write(&ifo, text).unwrap();
    expect_invalid_naming(&t, import_again(&t), "dict.idx");

    let t = TestData::new();
    fs::create_dir_all(src_of(&t)).unwrap();
    let ifo = write_stardict(&src_of(&t), "dict", &StardictSpec::html());
    fs::write(&ifo, "not an ifo").unwrap();
    expect_invalid_naming(&t, import_again(&t), "dict.ifo");

    let t = TestData::new();
    fs::create_dir_all(src_of(&t)).unwrap();
    write_stardict(
        &src_of(&t),
        "dict",
        &StardictSpec {
            dz: true,
            ..StardictSpec::html()
        },
    );
    fs::write(src_of(&t).join("dict.dict.dz"), b"\x1f\x8bgarbage").unwrap();
    expect_invalid_naming(&t, import_again(&t), "dict.dict.dz");
}

#[test]
fn cancellation_leaves_nothing() {
    let t = TestData::new();
    let src = t.dir.path().join("src");
    fs::create_dir_all(&src).unwrap();
    let ifo = write_stardict(
        &src,
        "dict",
        &StardictSpec {
            dz: true,
            ..StardictSpec::html()
        },
    );
    let c = CancelFlag::new();
    c.cancel();
    let err = import(&t.db(), &t.paths, &ifo, &ImportOptions::default(), &c).unwrap_err();
    assert!(matches!(err, CoreError::Cancelled));
    assert!(partial_is_empty(&t));
    assert!(
        registry::list(&t.db(), &t.paths)
            .unwrap()
            .dictionaries
            .is_empty()
    );
}

#[cfg(unix)]
#[test]
fn unwritable_data_dir_leaves_nothing() {
    use std::os::unix::fs::PermissionsExt;
    let t = TestData::new();
    let src = t.dir.path().join("src");
    fs::create_dir_all(&src).unwrap();
    let ifo = write_stardict(&src, "dict", &StardictSpec::html());
    let partial = t.paths.partial_dir();
    fs::set_permissions(&partial, fs::Permissions::from_mode(0o555)).unwrap();
    if fs::write(partial.join("probe"), b"").is_ok() {
        return; // running as root
    }
    let r = import(
        &t.db(),
        &t.paths,
        &ifo,
        &ImportOptions::default(),
        &CancelFlag::new(),
    );
    fs::set_permissions(&partial, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(matches!(r, Err(CoreError::NotWritable { .. })), "{r:?}");
    assert!(partial_is_empty(&t));
    assert!(
        registry::list(&t.db(), &t.paths)
            .unwrap()
            .dictionaries
            .is_empty()
    );
}
