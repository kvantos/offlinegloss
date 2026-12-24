//! StarDict import (research.md R5, data-model.md §5 "StarDict import").
//!
//! The dictionary is converted once into a regular `.ogdict`: `.ifo` header,
//! `.idx` (word, offset, size), optional `.syn` (synonym → idx index), and the
//! articles from `.dict` or the gzip-compatible `.dict.dz`.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use super::activate::activate;
use super::install::map_create_err;
use super::ogdict::{DictKind, DictMeta, KeySpec, MetaInput, OgdictWriter, Origin, is_valid_id};
use super::{Entry, EntryBody};
use crate::cancel::CancelFlag;
use crate::paths::Paths;
use crate::userdata::db::UserDb;
use crate::{CoreError, Result};

/// Parsed `.ifo` header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ifo {
    pub path: PathBuf,
    pub version: String,
    pub bookname: String,
    pub wordcount: u64,
    pub synwordcount: Option<u64>,
    pub idxfilesize: Option<u64>,
    /// 32 or 64.
    pub idxoffsetbits: u8,
    pub sametypesequence: Option<String>,
    pub author: Option<String>,
    pub website: Option<String>,
    pub description: Option<String>,
}

impl Ifo {
    pub fn read(path: &Path) -> Result<Self> {
        let bytes = fs::read(path).map_err(|e| CoreError::io(path, e))?;
        let text = String::from_utf8_lossy(&bytes);
        let mut lines = text.lines();
        let magic = lines
            .next()
            .unwrap_or("")
            .trim_start_matches('\u{feff}')
            .trim();
        if magic != "StarDict's dict ifo file" {
            return Err(CoreError::invalid(
                path,
                "not a StarDict .ifo file (bad first line)",
            ));
        }
        let kv: HashMap<&str, &str> = lines
            .filter_map(|l| l.split_once('='))
            .map(|(k, v)| (k.trim(), v.trim()))
            .collect();
        let get = |k: &str| kv.get(k).map(|v| v.to_string()).filter(|v| !v.is_empty());
        let num = |k: &str| -> Result<Option<u64>> {
            get(k)
                .map(|v| {
                    v.parse()
                        .map_err(|_| CoreError::invalid(path, format!("{k}={v} is not a number")))
                })
                .transpose()
        };
        let version = get("version").unwrap_or_default();
        if version != "2.4.2" && version != "3.0.0" {
            return Err(CoreError::invalid(
                path,
                format!("unsupported StarDict version '{version}'"),
            ));
        }
        let bookname =
            get("bookname").ok_or_else(|| CoreError::invalid(path, "bookname is missing"))?;
        let wordcount =
            num("wordcount")?.ok_or_else(|| CoreError::invalid(path, "wordcount is missing"))?;
        let idxoffsetbits = match (version.as_str(), get("idxoffsetbits").as_deref()) {
            (_, None | Some("32")) => 32,
            ("3.0.0", Some("64")) => 64,
            (_, Some(v)) => {
                return Err(CoreError::invalid(
                    path,
                    format!("unsupported idxoffsetbits={v}"),
                ));
            }
        };
        Ok(Ifo {
            path: path.to_path_buf(),
            version,
            bookname,
            wordcount,
            synwordcount: num("synwordcount")?,
            idxfilesize: num("idxfilesize")?,
            idxoffsetbits,
            sametypesequence: get("sametypesequence"),
            author: get("author"),
            website: get("website"),
            description: get("description"),
        })
    }

    /// The default dictionary id: an ASCII slug of `bookname`, or
    /// `stardict-<hash>` when the name has too few ASCII letters.
    pub fn default_id(&self) -> String {
        slug_id(&self.bookname)
    }
}

/// `"CC-CEDICT (2026)"` → `cc-cedict-2026`. Names without enough ASCII
/// letters/digits (e.g. Cyrillic) get a stable `stardict-<8 hex>` id.
pub fn slug_id(name: &str) -> String {
    let mut s = String::new();
    for c in name.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            s.push(c);
        } else if !s.ends_with('-') && !s.is_empty() {
            s.push('-');
        }
    }
    let mut s = s.trim_end_matches('-').to_owned();
    s.truncate(64);
    let s = s.trim_end_matches('-').to_owned();
    if s.chars().filter(|c| c.is_ascii_alphabetic()).count() >= 2 {
        return s;
    }
    let hash = Sha256::digest(name.as_bytes());
    format!(
        "stardict-{}",
        hash[..4]
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    )
}

/// One `.idx` record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdxRecord {
    pub word: String,
    pub offset: u64,
    pub size: u32,
}

/// Finds `<stem>.<ext>` or `<stem>.<ext>.gz` / `.dz` next to the `.ifo`.
fn sibling(ifo: &Path, ext: &str, compressed: &str) -> Option<(PathBuf, bool)> {
    let plain = ifo.with_extension(ext);
    if plain.exists() {
        return Some((plain, false));
    }
    let comp = ifo.with_extension(format!("{ext}.{compressed}"));
    comp.exists().then_some((comp, true))
}

fn read_maybe_gz(path: &Path, gz: bool) -> Result<Vec<u8>> {
    let file = File::open(path).map_err(|e| CoreError::io(path, e))?;
    let mut buf = Vec::new();
    let res = if gz {
        flate2::read::MultiGzDecoder::new(BufReader::new(file)).read_to_end(&mut buf)
    } else {
        BufReader::new(file).read_to_end(&mut buf)
    };
    res.map_err(|e| CoreError::invalid(path, format!("cannot read: {e}")))?;
    Ok(buf)
}

/// Splits `NUL`-terminated words followed by a fixed-size big-endian tail.
fn split_records<'a>(data: &'a [u8], tail: usize, path: &Path) -> Result<Vec<(String, &'a [u8])>> {
    let mut out = Vec::new();
    let mut rest = data;
    while !rest.is_empty() {
        let nul = rest
            .iter()
            .position(|&b| b == 0)
            .ok_or_else(|| CoreError::invalid(path, "truncated record (no word terminator)"))?;
        let end = nul + 1 + tail;
        if rest.len() < end {
            return Err(CoreError::invalid(path, "truncated record"));
        }
        let word = String::from_utf8_lossy(&rest[..nul]).into_owned();
        out.push((word, &rest[nul + 1..end]));
        rest = &rest[end..];
    }
    Ok(out)
}

pub fn read_idx(ifo: &Ifo) -> Result<Vec<IdxRecord>> {
    let (path, gz) = sibling(&ifo.path, "idx", "gz").ok_or_else(|| {
        CoreError::invalid(
            ifo.path.with_extension("idx"),
            "index file (.idx) is missing",
        )
    })?;
    let data = read_maybe_gz(&path, gz)?;
    if let Some(size) = ifo.idxfilesize
        && size != data.len() as u64
    {
        return Err(CoreError::invalid(
            &path,
            format!(
                "size {} does not match idxfilesize={size} in .ifo",
                data.len()
            ),
        ));
    }
    let off_len = if ifo.idxoffsetbits == 64 { 8 } else { 4 };
    let records: Vec<IdxRecord> = split_records(&data, off_len + 4, &path)?
        .into_iter()
        .map(|(word, tail)| {
            let (o, s) = tail.split_at(off_len);
            let offset = o.iter().fold(0u64, |acc, &b| (acc << 8) | u64::from(b));
            let size = u32::from_be_bytes(s.try_into().expect("4 bytes"));
            IdxRecord { word, offset, size }
        })
        .collect();
    if records.len() as u64 != ifo.wordcount {
        return Err(CoreError::invalid(
            &path,
            format!(
                "{} words, but wordcount={} in .ifo",
                records.len(),
                ifo.wordcount
            ),
        ));
    }
    Ok(records)
}

/// Synonyms as `(word, idx index)`; empty without a `.syn` file.
pub fn read_syn(ifo: &Ifo, idx_len: usize) -> Result<Vec<(String, usize)>> {
    let Some((path, gz)) = sibling(&ifo.path, "syn", "gz") else {
        return Ok(vec![]);
    };
    let data = read_maybe_gz(&path, gz)?;
    split_records(&data, 4, &path)?
        .into_iter()
        .map(|(w, t)| {
            let i = u32::from_be_bytes(t.try_into().expect("4 bytes")) as usize;
            if i >= idx_len {
                return Err(CoreError::invalid(
                    &path,
                    format!("synonym '{w}' points to missing word {i}"),
                ));
            }
            Ok((w, i))
        })
        .collect()
}

/// Article converted from StarDict fields.
#[derive(Debug, Clone, PartialEq)]
pub struct Article {
    pub body: EntryBody,
    /// From a `t` (phonetic) field.
    pub pron: Option<String>,
}

fn is_html_type(t: u8) -> bool {
    matches!(t, b'h' | b'g' | b'x')
}

fn is_text_type(t: u8) -> bool {
    matches!(t, b'm' | b'l' | b'y' | b'k' | b'w')
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('\n', "<br>")
}

/// Splits raw article data into `(type, bytes)` fields.
fn fields(data: &[u8], same: Option<&str>) -> Option<Vec<(u8, Vec<u8>)>> {
    let mut out = Vec::new();
    let mut rest = data;
    let mut take = |t: u8, rest: &mut &[u8], last: bool| -> Option<()> {
        let bytes = if last {
            std::mem::take(rest).to_vec()
        } else if t.is_ascii_uppercase() {
            if rest.len() < 4 {
                return None;
            }
            let n = u32::from_be_bytes(rest[..4].try_into().ok()?) as usize;
            let v = rest.get(4..4 + n)?.to_vec();
            *rest = &rest[4 + n..];
            v
        } else {
            let nul = rest.iter().position(|&b| b == 0).unwrap_or(rest.len());
            let v = rest[..nul].to_vec();
            *rest = rest.get(nul + 1..).unwrap_or(&[]);
            v
        };
        out.push((t, bytes));
        Some(())
    };
    match same {
        Some(seq) => {
            let seq = seq.as_bytes();
            for (i, &t) in seq.iter().enumerate() {
                // The last field of a sametypesequence article has no
                // terminator or size: it runs to the end of the article.
                take(t, &mut rest, i + 1 == seq.len())?;
            }
        }
        None => {
            while let Some((&t, r)) = rest.split_first() {
                rest = r;
                take(t, &mut rest, false)?;
            }
        }
    }
    Some(out)
}

/// Converts raw article bytes; `None` when no field has a supported type.
pub fn convert_article(data: &[u8], same: Option<&str>) -> Option<Article> {
    let fields = fields(data, same)?;
    let mut pron = None;
    let mut parts: Vec<(bool, String)> = Vec::new();
    for (t, bytes) in fields {
        let text = String::from_utf8_lossy(&bytes).trim().to_owned();
        if text.is_empty() {
            continue;
        }
        if t == b't' {
            pron.get_or_insert(text);
        } else if is_html_type(t) {
            parts.push((true, text));
        } else if is_text_type(t) {
            parts.push((false, text));
        }
    }
    if parts.is_empty() {
        return None;
    }
    let body = if parts.iter().any(|(html, _)| *html) {
        let content = parts
            .into_iter()
            .map(|(html, t)| if html { t } else { escape_html(&t) })
            .collect::<Vec<_>>()
            .join("<br>");
        EntryBody::Html { content }
    } else {
        let content = parts
            .into_iter()
            .map(|(_, t)| t)
            .collect::<Vec<_>>()
            .join("\n\n");
        EntryBody::Text { content }
    };
    Some(Article { body, pron })
}

/// Options for [`import`].
#[derive(Debug, Clone, Default)]
pub struct ImportOptions {
    /// Dictionary id; default [`Ifo::default_id`].
    pub id: Option<String>,
    /// Replace an installed dictionary with the same id.
    pub replace: bool,
    /// Defaults to `["und"]`.
    pub source_langs: Option<Vec<String>>,
    pub target_langs: Option<Vec<String>>,
}

/// Outcome of an import.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportReport {
    pub meta: DictMeta,
    pub imported: u64,
    /// Articles without any supported field type.
    pub skipped: u64,
    pub synonyms: u64,
}

/// The id an import of `ifo` will use.
pub fn import_id(ifo: &Ifo, opts: &ImportOptions) -> Result<String> {
    let id = opts.id.clone().unwrap_or_else(|| ifo.default_id());
    if !is_valid_id(&id) {
        return Err(CoreError::InvalidInput(format!(
            "dictionary id '{id}' must match [a-z0-9-]{{2,64}}"
        )));
    }
    Ok(id)
}

/// Imports the StarDict dictionary described by `ifo_path`.
///
/// Writes `.partial/<id>.ogdict.tmp`, checking `cancel` between articles, then
/// activates it. On any error (including cancellation) temporary files are
/// removed and nothing is registered.
pub fn import(
    db: &UserDb,
    paths: &Paths,
    ifo_path: &Path,
    opts: &ImportOptions,
    cancel: &CancelFlag,
) -> Result<ImportReport> {
    let ifo = Ifo::read(ifo_path)?;
    let id = import_id(&ifo, opts)?;
    let idx = read_idx(&ifo)?;
    let syn = read_syn(&ifo, idx.len())?;
    let (dict_path, dz) = sibling(ifo_path, "dict", "dz").ok_or_else(|| {
        CoreError::invalid(
            ifo_path.with_extension("dict"),
            "article file (.dict or .dict.dz) is missing",
        )
    })?;

    let tmp = paths.partial_dir().join(format!("{id}.ogdict.tmp"));
    let dict_tmp = paths.partial_dir().join(format!("{id}.dict.tmp"));
    let result = (|| {
        if !opts.replace && super::registry::exists(db, &id)? {
            return Err(CoreError::Conflict(format!(
                "dictionary '{id}' is already installed (use replace)"
            )));
        }
        // Probe writability with a clear error before SQLite gets involved.
        let _ = fs::remove_file(&tmp);
        File::create(&tmp).map_err(|e| map_create_err(&tmp, e))?;
        fs::remove_file(&tmp).map_err(|e| CoreError::io(&tmp, e))?;

        let mut dict = if dz {
            decompress_to(&dict_path, &dict_tmp, cancel)?;
            File::open(&dict_tmp).map_err(|e| CoreError::io(&dict_tmp, e))?
        } else {
            File::open(&dict_path).map_err(|e| CoreError::io(&dict_path, e))?
        };
        let dict_len = dict
            .metadata()
            .map_err(|e| CoreError::io(&dict_path, e))?
            .len();

        let mut synonyms: Vec<Vec<String>> = vec![Vec::new(); idx.len()];
        for (word, i) in &syn {
            synonyms[*i].push(word.clone());
        }

        let mut writer = OgdictWriter::create(&tmp)?;
        let (mut imported, mut skipped, mut syn_count) = (0u64, 0u64, 0u64);
        let mut buf = Vec::new();
        for (i, rec) in idx.iter().enumerate() {
            cancel.check()?;
            if rec.offset + u64::from(rec.size) > dict_len {
                return Err(CoreError::invalid(
                    &dict_path,
                    format!(
                        "article '{}' lies beyond the end of the file (truncated?)",
                        rec.word
                    ),
                ));
            }
            buf.resize(rec.size as usize, 0);
            dict.seek(SeekFrom::Start(rec.offset))
                .and_then(|_| dict.read_exact(&mut buf))
                .map_err(|e| CoreError::io(&dict_path, e))?;
            let Some(article) = convert_article(&buf, ifo.sametypesequence.as_deref()) else {
                skipped += 1;
                continue;
            };
            let word = rec.word.trim();
            if word.is_empty() {
                skipped += 1;
                continue;
            }
            let keys: Vec<KeySpec> = synonyms[i]
                .iter()
                .filter(|s| s.trim() != word)
                .map(|s| KeySpec::variant(s.trim()))
                .collect();
            syn_count += keys.len() as u64;
            writer.add_entry(
                &Entry {
                    headword: word.to_owned(),
                    variants: vec![],
                    pron: article.pron,
                    pos: None,
                    body: article.body,
                },
                &keys,
            )?;
            imported += 1;
        }
        drop(dict);
        let _ = fs::remove_file(&dict_tmp);
        if imported == 0 {
            return Err(CoreError::invalid(
                &dict_path,
                format!("no article has a supported type ({skipped} skipped)"),
            ));
        }
        let today = crate::userdata::db::now_rfc3339()[..10].to_owned();
        writer.finish(MetaInput {
            id: id.clone(),
            name: ifo.bookname.clone(),
            version: format!("imported-{today}"),
            source_langs: opts
                .source_langs
                .clone()
                .unwrap_or_else(|| vec!["und".into()]),
            target_langs: opts
                .target_langs
                .clone()
                .unwrap_or_else(|| vec!["und".into()]),
            origin: Origin::Stardict,
            license: None,
            attribution: ifo.author.clone(),
            source_url: ifo.website.clone(),
            built_at: today,
            kind: DictKind::Dictionary,
        })?;
        let meta = activate(db, paths, &tmp, Some(&id), opts.replace, cancel)?;
        Ok(ImportReport {
            meta,
            imported,
            skipped,
            synonyms: syn_count,
        })
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
        let _ = fs::remove_file(tmp.with_extension("tmp-journal"));
    }
    let _ = fs::remove_file(&dict_tmp);
    result
}

fn decompress_to(src: &Path, dst: &Path, cancel: &CancelFlag) -> Result<()> {
    let file = File::open(src).map_err(|e| CoreError::io(src, e))?;
    let mut dec = flate2::read::MultiGzDecoder::new(BufReader::new(file));
    let mut out = std::io::BufWriter::new(File::create(dst).map_err(|e| map_create_err(dst, e))?);
    let mut buf = vec![0u8; 1 << 20];
    loop {
        cancel.check()?;
        let n = dec
            .read(&mut buf)
            .map_err(|e| CoreError::invalid(src, format!("corrupt .dict.dz: {e}")))?;
        if n == 0 {
            break;
        }
        std::io::Write::write_all(&mut out, &buf[..n]).map_err(|e| CoreError::io(dst, e))?;
    }
    std::io::Write::flush(&mut out).map_err(|e| CoreError::io(dst, e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs() {
        assert_eq!(slug_id("CC-CEDICT (2026)"), "cc-cedict-2026");
        assert_eq!(slug_id("  Babylon English  "), "babylon-english");
        let ru = slug_id("Большой китайско-русский");
        assert!(ru.starts_with("stardict-") && ru.len() == 17, "{ru}");
        assert_eq!(ru, slug_id("Большой китайско-русский"));
        assert!(is_valid_id(&slug_id(&"x".repeat(200))));
    }

    #[test]
    fn article_fields() {
        let a = convert_article(b"book", Some("m")).unwrap();
        assert_eq!(
            a.body,
            EntryBody::Text {
                content: "book".into()
            }
        );
        let a = convert_article(b"bUk\0<b>book</b>", Some("th")).unwrap();
        assert_eq!(a.pron.as_deref(), Some("bUk"));
        assert_eq!(
            a.body,
            EntryBody::Html {
                content: "<b>book</b>".into()
            }
        );
        // Without sametypesequence: type-prefixed fields; W (sound) skipped.
        let mut d = b"mone\0W".to_vec();
        d.extend_from_slice(&3u32.to_be_bytes());
        d.extend_from_slice(b"abc");
        d.extend_from_slice(b"ha<i>b</i>\0");
        let a = convert_article(&d, None).unwrap();
        assert_eq!(
            a.body,
            EntryBody::Html {
                content: "one<br>a<i>b</i>".into()
            }
        );
        assert!(convert_article(b"\x89PNG", Some("P")).is_none());
    }
}
