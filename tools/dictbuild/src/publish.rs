//! `dictbuild build` and `dictbuild publish` (tasks T046).

use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use offlinegloss_core::dict::catalog::{CATALOG_FORMAT, Catalog, CatalogItem};
use offlinegloss_core::dict::ogdict::{self, MetaInput, OgdictWriter, Origin};
use offlinegloss_core::lang::Lang;

use crate::fetch::{ensure_source, sha256};
use crate::sources::{Format, Output, SourcesFile};
use crate::{cedict, oewn, wiktextract};

/// zstd level for published files (research.md R2).
const ZSTD_LEVEL: i32 = 19;

/// Opens a source file, transparently decompressing `.gz`.
fn open_source(path: &Path) -> anyhow::Result<Box<dyn BufRead>> {
    let f = File::open(path).with_context(|| format!("opening {}", path.display()))?;
    Ok(if path.extension().is_some_and(|e| e == "gz") {
        Box::new(BufReader::with_capacity(
            1 << 20,
            flate2::read::MultiGzDecoder::new(f),
        ))
    } else {
        Box::new(BufReader::with_capacity(1 << 20, f))
    })
}

/// Result of building one output.
#[derive(Debug, Clone, PartialEq)]
pub enum Built {
    Written { path: PathBuf, entries: u64 },
    Skipped { entries: u64 },
}

/// Converts `input` into `<out_dir>/<id>.ogdict`. Insertion order is the
/// (pinned) source order, so the same input always gives the same bytes.
/// `forms` is the cached forms source of a thesaurus (see `Output::forms_source`).
pub fn build_one(
    sources: &SourcesFile,
    out: &Output,
    input: &Path,
    forms: Option<&Path>,
    out_dir: &Path,
) -> anyhow::Result<Built> {
    let src = sources.source_of(out);
    std::fs::create_dir_all(out_dir)?;
    let path = out_dir.join(format!("{}.ogdict", out.id));
    let _ = std::fs::remove_file(&path);
    let mut writer = OgdictWriter::create(&path)?;
    let mut entries = 0u64;
    let mut sink = |(e, keys): cedict::Converted| -> anyhow::Result<()> {
        writer.add_entry(&e, &keys)?;
        entries += 1;
        Ok(())
    };
    let reader = open_source(input)?;
    match src.format {
        Format::Cedict => cedict::convert(reader, &mut sink)?,
        Format::Wiktextract => {
            let lang = out.lang_code.as_deref().expect("checked on load");
            let bad = wiktextract::convert(reader, lang, &mut sink)?;
            if bad > 0 {
                eprintln!("  {}: skipped {bad} malformed lines", out.id);
            }
        }
        Format::Wnlmf => {
            let lmf = oewn::read_lmf(reader)?;
            let forms = forms.context("a thesaurus needs its forms source")?;
            let (wikt, bad) = oewn::scan_wiktionary(open_source(forms)?, &oewn::wanted(&lmf))?;
            if bad > 0 {
                eprintln!("  {}: skipped {bad} malformed Wiktionary lines", out.id);
            }
            oewn::convert(&lmf, &wikt, &mut sink)?;
        }
    }
    if entries < sources.min_entries {
        drop(writer);
        let _ = std::fs::remove_file(&path);
        return Ok(Built::Skipped { entries });
    }
    writer.finish(MetaInput {
        id: out.id.clone(),
        name: out.name.clone(),
        version: src.version(),
        source_langs: out.source_langs.clone(),
        target_langs: out.target_langs.clone(),
        origin: Origin::Catalog,
        license: Some(out.license.clone()),
        attribution: Some(out.attribution.clone()),
        source_url: Some(out.source_url.clone()),
        built_at: src.date.clone(),
        kind: out.dict_kind(),
    })?;
    Ok(Built::Written { path, entries })
}

/// `dictbuild build`: every selected output (all if `only` is empty).
pub fn build(
    sources: &SourcesFile,
    cache: &Path,
    out_dir: &Path,
    only: &[String],
    check_reproducible: bool,
) -> anyhow::Result<()> {
    for out in selected(sources, only)? {
        let input = ensure_source(&out.source, sources.source_of(out), cache)?;
        let forms = match &out.forms_source {
            Some(key) => Some(ensure_source(key, &sources.sources[key], cache)?),
            None => None,
        };
        eprintln!("Building {}…", out.id);
        match build_one(sources, out, &input, forms.as_deref(), out_dir)? {
            Built::Skipped { entries } => eprintln!(
                "  {}: only {entries} entries (< {}), not published",
                out.id, sources.min_entries
            ),
            Built::Written { path, entries } => {
                eprintln!("  {}: {entries} entries", out.id);
                if check_reproducible {
                    let again = build_one(
                        sources,
                        out,
                        &input,
                        forms.as_deref(),
                        &out_dir.join(".repro"),
                    )?;
                    let Built::Written { path: p2, .. } = again else {
                        bail!("{}: second build differs in entry count", out.id)
                    };
                    let (a, b) = (sha256(&path)?, sha256(&p2)?);
                    std::fs::remove_file(&p2)?;
                    if a != b {
                        bail!("{} is not reproducible: {a} != {b}", out.id);
                    }
                    eprintln!("  {}: reproducible ({a})", out.id);
                }
            }
        }
    }
    let _ = std::fs::remove_dir(out_dir.join(".repro"));
    Ok(())
}

fn selected<'a>(sources: &'a SourcesFile, only: &[String]) -> anyhow::Result<Vec<&'a Output>> {
    for id in only {
        if !sources.dictionaries.iter().any(|d| &d.id == id) {
            bail!("unknown dictionary '{id}' (not in sources.toml)");
        }
    }
    Ok(sources
        .dictionaries
        .iter()
        .filter(|d| only.is_empty() || only.contains(&d.id))
        .collect())
}

/// `dictbuild publish`: compresses every built `.ogdict` in `out_dir` into
/// `dist_dir` and writes a validated `catalog.json` whose URLs start with
/// `base_url`. Returns the catalog.
pub fn publish(
    sources: &SourcesFile,
    out_dir: &Path,
    dist_dir: &Path,
    base_url: &str,
    generated_at: &str,
) -> anyhow::Result<Catalog> {
    std::fs::create_dir_all(dist_dir)?;
    let mut items = Vec::new();
    for out in &sources.dictionaries {
        let raw = out_dir.join(format!("{}.ogdict", out.id));
        if !raw.exists() {
            continue;
        }
        let meta = ogdict::validate(&raw)?;
        let file_name = format!("{}-{}.ogdict.zst", meta.id, meta.version);
        let zst = dist_dir.join(&file_name);
        {
            let mut input = File::open(&raw)?;
            let mut enc = zstd::stream::Encoder::new(File::create(&zst)?, ZSTD_LEVEL)?;
            enc.include_checksum(true)?;
            std::io::copy(&mut input, &mut enc)?;
            enc.finish()?.sync_all()?;
        }
        let langs = |v: &[String]| -> anyhow::Result<Vec<Lang>> {
            v.iter()
                .map(|l| {
                    l.parse()
                        .map_err(|_| anyhow::anyhow!("{}: unsupported language '{l}'", out.id))
                })
                .collect()
        };
        items.push(CatalogItem {
            id: meta.id.clone(),
            kind: meta.kind,
            name: meta.name.clone(),
            version: meta.version.clone(),
            source_langs: langs(&meta.source_langs)?,
            target_langs: langs(&meta.target_langs)?,
            entries: meta.entry_count,
            download_size: std::fs::metadata(&zst)?.len(),
            installed_size: std::fs::metadata(&raw)?.len(),
            sha256: sha256(&zst)?,
            url: format!("{}/{file_name}", base_url.trim_end_matches('/')),
            license: out.license.clone(),
            attribution: out.attribution.clone(),
            source_url: out.source_url.clone(),
            description: out.description.clone(),
        });
        eprintln!("Published {file_name}");
    }
    if items.is_empty() {
        bail!(
            "nothing to publish in {} (run `dictbuild build` first)",
            out_dir.display()
        );
    }
    let catalog = Catalog {
        format: CATALOG_FORMAT,
        generated_at: generated_at.to_owned(),
        dictionaries: items,
    };
    let json = serde_json::to_string_pretty(&catalog)?;
    // Same validation the app applies.
    Catalog::parse(&json).context("generated catalog is invalid")?;
    std::fs::write(dist_dir.join("catalog.json"), json + "\n")?;
    Ok(catalog)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::io::Write;

    use offlinegloss_core::cancel::CancelFlag;
    use offlinegloss_core::dict::LookupQuery;
    use offlinegloss_core::dict::install::install_from_part;
    use offlinegloss_core::dict::lookup::lookup;
    use offlinegloss_core::dict::registry::open_enabled;
    use offlinegloss_core::test_util::TestData;

    use super::*;
    use crate::sources::Source;

    const CEDICT: &str = "\
# CC-CEDICT test sample (hand-written)
圖書館 图书馆 [tu2 shu1 guan3] /library/CL:家[jia1]/
書 书 [shu1] /book/letter/
綠 绿 [lu:4] /green/
";

    fn setup(dir: &Path, min_entries: u64) -> (SourcesFile, PathBuf) {
        let cache = dir.join("cache");
        std::fs::create_dir_all(&cache).unwrap();
        let mut src = Source {
            format: Format::Cedict,
            url: "https://example.invalid/cedict.txt.gz".into(),
            mirror_url: None,
            sha256: String::new(),
            date: "2026-11-30".into(),
        };
        let file = cache.join(src.cache_name("cedict"));
        let mut gz = flate2::write::GzEncoder::new(
            File::create(&file).unwrap(),
            flate2::Compression::default(),
        );
        gz.write_all(CEDICT.as_bytes()).unwrap();
        gz.finish().unwrap();
        src.sha256 = sha256(&file).unwrap();
        let sources = SourcesFile {
            min_entries,
            sources: BTreeMap::from([("cedict".to_owned(), src)]),
            dictionaries: vec![Output {
                id: "cc-cedict".into(),
                name: "CC-CEDICT Chinese–English".into(),
                source: "cedict".into(),
                lang_code: None,
                source_langs: vec!["zh".into()],
                target_langs: vec!["en".into()],
                license: "CC BY-SA 4.0".into(),
                attribution: "CC-CEDICT contributors".into(),
                source_url: "https://cc-cedict.org/".into(),
                description: None,
                kind: None,
                forms_source: None,
            }],
        };
        (sources, cache)
    }

    #[test]
    fn build_publish_install_round_trip() {
        let tmp = tempfile::tempdir().unwrap();
        let (sources, cache) = setup(tmp.path(), 1);
        let out = tmp.path().join("out");
        build(&sources, &cache, &out, &[], true).unwrap();
        let catalog = publish(
            &sources,
            &out,
            &tmp.path().join("dist"),
            "https://example.org/r",
            "2026-12-06T00:00:00Z",
        )
        .unwrap();
        let item = &catalog.dictionaries[0];
        assert_eq!(
            (item.id.as_str(), item.version.as_str(), item.entries),
            ("cc-cedict", "2026.11.30", 3)
        );
        assert_eq!(
            item.url,
            "https://example.org/r/cc-cedict-2026.11.30.ogdict.zst"
        );

        // The published file installs with the app's own pipeline.
        let t = TestData::new();
        let part = item.part_path(&t.paths);
        std::fs::copy(
            tmp.path().join("dist/cc-cedict-2026.11.30.ogdict.zst"),
            &part,
        )
        .unwrap();
        install_from_part(&t.db(), &t.paths, item, &part, &CancelFlag::new()).unwrap();
        let dicts = open_enabled(&t.db(), &t.paths, &[]).unwrap();
        for q in ["图书馆", "圖書館", "tushuguan", "lv"] {
            assert_eq!(
                lookup(&dicts, &LookupQuery::new(q)).unwrap().hits.len(),
                1,
                "{q}"
            );
        }
    }

    #[test]
    fn rebuilding_gives_identical_files() {
        let tmp = tempfile::tempdir().unwrap();
        let (sources, cache) = setup(tmp.path(), 1);
        build(&sources, &cache, &tmp.path().join("a"), &[], false).unwrap();
        build(&sources, &cache, &tmp.path().join("b"), &[], false).unwrap();
        assert_eq!(
            sha256(&tmp.path().join("a/cc-cedict.ogdict")).unwrap(),
            sha256(&tmp.path().join("b/cc-cedict.ogdict")).unwrap()
        );
    }

    #[test]
    fn small_directions_are_skipped() {
        let tmp = tempfile::tempdir().unwrap();
        let (sources, cache) = setup(tmp.path(), 1000);
        let out = tmp.path().join("out");
        build(&sources, &cache, &out, &[], false).unwrap();
        assert!(!out.join("cc-cedict.ogdict").exists());
        assert!(
            publish(
                &sources,
                &out,
                &tmp.path().join("dist"),
                "https://x.org",
                "t"
            )
            .is_err()
        );
    }

    #[test]
    fn unpinned_source_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut sources, cache) = setup(tmp.path(), 1);
        let src = sources.sources.get_mut("cedict").unwrap();
        src.sha256 = String::new();
        let err = build(&sources, &cache, &tmp.path().join("o"), &[], false).unwrap_err();
        assert!(err.to_string().contains("not pinned"), "{err}");
    }

    #[test]
    fn committed_sources_file_parses() {
        let s =
            SourcesFile::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("sources.toml")).unwrap();
        assert!(s.dictionaries.iter().any(|d| d.id == "cc-cedict"));
        assert!(s.dictionaries.iter().any(|d| d.id == "wikt-en-ru"));
    }
}
