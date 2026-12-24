//! `.ogdict` dictionary files: one read-only SQLite database per dictionary
//! (data-model.md §1, format_version 1).

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use super::{Entry, EntryBody, Sense};
use crate::normalize::{normalize_key, pinyin_key};
use crate::{CoreError, Result};

/// The only format version this build reads and writes (data-model.md Meta.format_version).
pub const FORMAT_VERSION: u32 = 1;

const SCHEMA: &str = "
CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE entries (
    id          INTEGER PRIMARY KEY,
    headword    TEXT NOT NULL,
    variants    TEXT,
    pron        TEXT,
    pos         TEXT,
    body_format TEXT NOT NULL CHECK (body_format IN ('structured', 'html', 'text')),
    body        TEXT NOT NULL
);
CREATE TABLE keys (
    key       TEXT NOT NULL,
    kind      INTEGER NOT NULL CHECK (kind BETWEEN 0 AND 3),
    entry_id  INTEGER NOT NULL REFERENCES entries(id),
    form      TEXT,
    form_tags TEXT
);
";

/// Where a dictionary came from (data-model.md Meta.origin).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    Catalog,
    Stardict,
}

impl Origin {
    pub fn as_str(self) -> &'static str {
        match self {
            Origin::Catalog => "catalog",
            Origin::Stardict => "stardict",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "catalog" => Some(Origin::Catalog),
            "stardict" => Some(Origin::Stardict),
            _ => None,
        }
    }
}

/// What a file holds (specs/009-phrase-finder data-model.md §3 Meta.kind). Stored as meta
/// `kind` only for thesauri, so dictionary files stay byte-identical to older builds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DictKind {
    #[default]
    Dictionary,
    Thesaurus,
    /// A kind of a newer build; such files and catalog items are not used.
    #[serde(other)]
    Other,
}

impl DictKind {
    pub fn as_str(self) -> &'static str {
        match self {
            DictKind::Dictionary => "dictionary",
            DictKind::Thesaurus => "thesaurus",
            DictKind::Other => "other",
        }
    }

    pub fn is_dictionary(&self) -> bool {
        *self == DictKind::Dictionary
    }
}

/// Kind of an index key (data-model.md Keys.kind).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyKind {
    Headword = 0,
    Variant = 1,
    Form = 2,
    Pinyin = 3,
}

impl KeyKind {
    fn from_i64(v: i64) -> Option<Self> {
        match v {
            0 => Some(KeyKind::Headword),
            1 => Some(KeyKind::Variant),
            2 => Some(KeyKind::Form),
            3 => Some(KeyKind::Pinyin),
            _ => None,
        }
    }
}

/// Dictionary metadata (data-model.md §1 `meta`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DictMeta {
    pub format_version: u32,
    pub id: String,
    pub name: String,
    pub version: String,
    pub source_langs: Vec<String>,
    pub target_langs: Vec<String>,
    pub origin: Origin,
    pub license: Option<String>,
    pub attribution: Option<String>,
    pub source_url: Option<String>,
    pub entry_count: u64,
    pub built_at: String,
    pub kind: DictKind,
}

/// Metadata supplied when finishing a new dictionary; `entry_count` is computed.
#[derive(Debug, Clone)]
pub struct MetaInput {
    pub id: String,
    pub name: String,
    pub version: String,
    pub source_langs: Vec<String>,
    pub target_langs: Vec<String>,
    pub origin: Origin,
    pub license: Option<String>,
    pub attribution: Option<String>,
    pub source_url: Option<String>,
    pub built_at: String,
    pub kind: DictKind,
}

/// An extra index key for an entry. Headword and variant keys are added automatically.
#[derive(Debug, Clone)]
pub struct KeySpec {
    pub kind: KeyKind,
    /// Raw text; normalized by the writer (pinyin keys with [`pinyin_key`]).
    pub text: String,
    /// Grammatical tags for inflected forms, e.g. `instrumental plural`.
    pub tags: Option<String>,
}

impl KeySpec {
    pub fn form(text: impl Into<String>, tags: Option<&str>) -> Self {
        Self {
            kind: KeyKind::Form,
            text: text.into(),
            tags: tags.map(str::to_owned),
        }
    }
    pub fn pinyin(text: impl Into<String>) -> Self {
        Self {
            kind: KeyKind::Pinyin,
            text: text.into(),
            tags: None,
        }
    }
    pub fn variant(text: impl Into<String>) -> Self {
        Self {
            kind: KeyKind::Variant,
            text: text.into(),
            tags: None,
        }
    }
}

/// Meta.id: `[a-z0-9-]{2,64}`.
pub fn is_valid_id(id: &str) -> bool {
    (2..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn check_meta(path: &Path, m: &MetaInput) -> Result<()> {
    let bad = |r: &str| Err(CoreError::invalid(path, r));
    if !is_valid_id(&m.id) {
        return bad(&format!("meta id '{}' must match [a-z0-9-]{{2,64}}", m.id));
    }
    if m.name.trim().is_empty() {
        return bad("meta name must not be empty");
    }
    if m.version.trim().is_empty() {
        return bad("meta version must not be empty");
    }
    if m.source_langs.is_empty() || m.target_langs.is_empty() {
        return bad("meta source_langs and target_langs must not be empty");
    }
    if m.origin == Origin::Catalog {
        for (k, v) in [
            ("license", &m.license),
            ("attribution", &m.attribution),
            ("source_url", &m.source_url),
        ] {
            if v.as_deref().is_none_or(|s| s.trim().is_empty()) {
                return bad(&format!("meta {k} is required for catalog dictionaries"));
            }
        }
    }
    Ok(())
}

#[derive(Serialize, Deserialize)]
struct StructuredBody {
    senses: Vec<Sense>,
    #[serde(default)]
    notes: Option<String>,
}

fn encode_body(body: &EntryBody) -> (&'static str, String) {
    match body {
        EntryBody::Structured { senses, notes } => (
            "structured",
            serde_json::to_string(&StructuredBody {
                senses: senses.clone(),
                notes: notes.clone(),
            })
            .expect("structured body is serializable"),
        ),
        EntryBody::Html { content } => ("html", content.clone()),
        EntryBody::Text { content } => ("text", content.clone()),
    }
}

/// Writes a new `.ogdict` file. Call [`OgdictWriter::finish`] to make it valid;
/// an unfinished file must be deleted by the caller.
pub struct OgdictWriter {
    conn: Connection,
    path: PathBuf,
    entries: u64,
}

impl OgdictWriter {
    pub fn create(path: &Path) -> Result<Self> {
        if path.exists() {
            return Err(CoreError::Conflict(format!(
                "{} already exists",
                path.display()
            )));
        }
        let conn = Connection::open(path)?;
        conn.execute_batch("PRAGMA journal_mode = OFF; PRAGMA synchronous = OFF;")?;
        conn.execute_batch(SCHEMA)?;
        conn.execute_batch("BEGIN")?;
        Ok(Self {
            conn,
            path: path.to_path_buf(),
            entries: 0,
        })
    }

    /// Adds an entry with its headword and variant keys plus `extra` keys
    /// (forms, pinyin). Keys are normalized and de-duplicated per entry.
    pub fn add_entry(&mut self, entry: &Entry, extra: &[KeySpec]) -> Result<i64> {
        if entry.headword.trim().is_empty() {
            return Err(CoreError::invalid(
                &self.path,
                "entry headword must not be empty",
            ));
        }
        let (format, body) = encode_body(&entry.body);
        let variants = (!entry.variants.is_empty())
            .then(|| serde_json::to_string(&entry.variants).expect("strings serialize"));
        self.conn
            .prepare_cached(
                "INSERT INTO entries (headword, variants, pron, pos, body_format, body)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?
            .execute(params![
                entry.headword,
                variants,
                entry.pron,
                entry.pos,
                format,
                body
            ])?;
        let id = self.conn.last_insert_rowid();
        self.entries += 1;

        let mut seen = HashSet::new();
        let auto = std::iter::once(KeySpec {
            kind: KeyKind::Headword,
            text: entry.headword.clone(),
            tags: None,
        })
        .chain(entry.variants.iter().map(KeySpec::variant));
        let mut stmt = self.conn.prepare_cached(
            "INSERT INTO keys (key, kind, entry_id, form, form_tags) VALUES (?1, ?2, ?3, ?4, ?5)",
        )?;
        for spec in auto.chain(extra.iter().cloned()) {
            let key = match spec.kind {
                KeyKind::Pinyin => match pinyin_key(&spec.text) {
                    Some(k) => k,
                    None => continue,
                },
                _ => normalize_key(&spec.text),
            };
            if key.is_empty() || !seen.insert((key.clone(), spec.kind, spec.tags.clone())) {
                continue;
            }
            let form = (spec.kind == KeyKind::Form).then_some(spec.text.as_str());
            stmt.execute(params![key, spec.kind as i64, id, form, spec.tags])?;
        }
        Ok(id)
    }

    /// Writes metadata, commits, builds the index and compacts the file.
    pub fn finish(self, meta: MetaInput) -> Result<DictMeta> {
        check_meta(&self.path, &meta)?;
        let full = DictMeta {
            format_version: FORMAT_VERSION,
            id: meta.id,
            name: meta.name,
            version: meta.version,
            source_langs: meta.source_langs,
            target_langs: meta.target_langs,
            origin: meta.origin,
            license: meta.license,
            attribution: meta.attribution,
            source_url: meta.source_url,
            entry_count: self.entries,
            built_at: meta.built_at,
            kind: meta.kind,
        };
        let rows: Vec<(&str, Option<String>)> = vec![
            ("format_version", Some(FORMAT_VERSION.to_string())),
            ("id", Some(full.id.clone())),
            ("name", Some(full.name.clone())),
            ("version", Some(full.version.clone())),
            ("source_langs", Some(full.source_langs.join(","))),
            ("target_langs", Some(full.target_langs.join(","))),
            ("origin", Some(full.origin.as_str().to_owned())),
            ("license", full.license.clone()),
            ("attribution", full.attribution.clone()),
            ("source_url", full.source_url.clone()),
            ("entry_count", Some(full.entry_count.to_string())),
            ("built_at", Some(full.built_at.clone())),
            (
                "kind",
                (!full.kind.is_dictionary()).then(|| full.kind.as_str().to_owned()),
            ),
        ];
        {
            let mut stmt = self
                .conn
                .prepare("INSERT INTO meta (key, value) VALUES (?1, ?2)")?;
            for (k, v) in rows {
                if let Some(v) = v {
                    stmt.execute(params![k, v])?;
                }
            }
        }
        self.conn.execute_batch(
            "COMMIT;
             CREATE INDEX keys_key ON keys (key, kind);
             ANALYZE;
             VACUUM;",
        )?;
        Ok(full)
    }
}

/// An index key matching a query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyHit {
    pub entry_id: i64,
    pub kind: KeyKind,
    pub form: Option<String>,
    pub form_tags: Option<String>,
}

/// A read-only open dictionary.
pub struct Ogdict {
    conn: Connection,
    meta: DictMeta,
    path: PathBuf,
}

impl std::fmt::Debug for Ogdict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ogdict").field("path", &self.path).finish()
    }
}

fn kinds_sql(kinds: &[KeyKind]) -> String {
    let mut s = String::new();
    for (i, k) in kinds.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let _ = write!(s, "{}", *k as i64);
    }
    s
}

/// Smallest string greater than every string starting with `prefix`.
fn prefix_upper_bound(prefix: &str) -> Option<String> {
    let mut chars: Vec<char> = prefix.chars().collect();
    while let Some(last) = chars.pop() {
        let mut next = last as u32 + 1;
        if (0xD800..=0xDFFF).contains(&next) {
            next = 0xE000;
        }
        if let Some(c) = char::from_u32(next) {
            chars.push(c);
            return Some(chars.into_iter().collect());
        }
    }
    None
}

impl Ogdict {
    /// Opens a dictionary read-only and reads its metadata. Any problem with the
    /// file is reported as [`CoreError::InvalidData`].
    pub fn open(path: &Path) -> Result<Self> {
        let inv = |e: rusqlite::Error| CoreError::invalid(path, e.to_string());
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(inv)?;
        let map: HashMap<String, String> = {
            let mut stmt = conn.prepare("SELECT key, value FROM meta").map_err(inv)?;
            stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .map_err(inv)?
                .collect::<std::result::Result<_, _>>()
                .map_err(inv)?
        };
        let meta = parse_meta(path, &map)?;
        Ok(Self {
            conn,
            meta,
            path: path.to_path_buf(),
        })
    }

    pub fn meta(&self) -> &DictMeta {
        &self.meta
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Keys equal to `key` (already normalized) of the given kinds.
    pub fn find(&self, key: &str, kinds: &[KeyKind]) -> Result<Vec<KeyHit>> {
        let sql = format!(
            "SELECT entry_id, kind, form, form_tags FROM keys
             WHERE key = ?1 AND kind IN ({}) ORDER BY kind, entry_id",
            kinds_sql(kinds)
        );
        let mut stmt = self.conn.prepare_cached(&sql)?;
        let rows = stmt.query_map(params![key], row_to_hit)?;
        Ok(rows
            .filter_map(|r| r.transpose())
            .collect::<std::result::Result<_, _>>()?)
    }

    /// Entries with a key starting with `prefix`, in key order, de-duplicated.
    pub fn prefix_entries(
        &self,
        prefix: &str,
        kinds: &[KeyKind],
        limit: usize,
    ) -> Result<Vec<KeyHit>> {
        let mut out: Vec<KeyHit> = Vec::new();
        let mut seen = HashSet::new();
        for hit in self
            .prefix_rows(prefix, kinds, limit * 4, false)?
            .into_iter()
        {
            if let Some(hit) = hit.into_hit()
                && seen.insert(hit.entry_id)
            {
                out.push(hit);
                if out.len() == limit {
                    break;
                }
            }
        }
        Ok(out)
    }

    /// Distinct headwords of entries with a key starting with `prefix`.
    pub fn prefix_headwords(
        &self,
        prefix: &str,
        kinds: &[KeyKind],
        limit: usize,
    ) -> Result<Vec<String>> {
        let mut out: Vec<String> = Vec::new();
        for row in self.prefix_rows(prefix, kinds, limit * 4, true)? {
            if let PrefixRow::Headword(h) = row
                && !out.contains(&h)
            {
                out.push(h);
                if out.len() == limit {
                    break;
                }
            }
        }
        Ok(out)
    }

    fn prefix_rows(
        &self,
        prefix: &str,
        kinds: &[KeyKind],
        limit: usize,
        headword: bool,
    ) -> Result<Vec<PrefixRow>> {
        if prefix.is_empty() || limit == 0 {
            return Ok(Vec::new());
        }
        let select = if headword {
            "e.headword".to_owned()
        } else {
            "k.entry_id, k.kind, k.form, k.form_tags".to_owned()
        };
        let upper = prefix_upper_bound(prefix);
        let sql = format!(
            "SELECT {select} FROM keys k JOIN entries e ON e.id = k.entry_id
             WHERE k.key >= ?1 {} AND k.kind IN ({})
             ORDER BY k.key, k.entry_id LIMIT ?3",
            if upper.is_some() {
                "AND k.key < ?2"
            } else {
                "AND ?2 IS NULL"
            },
            kinds_sql(kinds)
        );
        let mut stmt = self.conn.prepare_cached(&sql)?;
        let rows = stmt.query_map(params![prefix, upper, limit as i64], |r| {
            if headword {
                Ok(PrefixRow::Headword(r.get(0)?))
            } else {
                Ok(PrefixRow::Hit(row_to_hit(r)?))
            }
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn entry(&self, id: i64) -> Result<Entry> {
        let row = self
            .conn
            .prepare_cached(
                "SELECT headword, variants, pron, pos, body_format, body FROM entries WHERE id = ?1",
            )?
            .query_row(params![id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                ))
            })
            .optional()?
            .ok_or_else(|| CoreError::NotFound(format!("entry {id} in {}", self.meta.id)))?;
        let (headword, variants, pron, pos, format, body) = row;
        let variants = match variants {
            Some(v) => serde_json::from_str(&v)
                .map_err(|e| CoreError::invalid(&self.path, format!("entry {id} variants: {e}")))?,
            None => Vec::new(),
        };
        let body = match format.as_str() {
            "structured" => {
                let b: StructuredBody = serde_json::from_str(&body)
                    .map_err(|e| CoreError::invalid(&self.path, format!("entry {id} body: {e}")))?;
                EntryBody::Structured {
                    senses: b.senses,
                    notes: b.notes,
                }
            }
            "html" => EntryBody::Html { content: body },
            "text" => EntryBody::Text { content: body },
            other => {
                return Err(CoreError::invalid(
                    &self.path,
                    format!("entry {id}: unknown body_format '{other}'"),
                ));
            }
        };
        Ok(Entry {
            headword,
            variants,
            pron,
            pos,
            body,
        })
    }

    fn entry_count(&self) -> Result<u64> {
        let n: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM entries", [], |r| r.get(0))?;
        Ok(n as u64)
    }

    fn quick_check(&self) -> Result<String> {
        Ok(self
            .conn
            .query_row("PRAGMA quick_check", [], |r| r.get(0))?)
    }
}

enum PrefixRow {
    Hit(Option<KeyHit>),
    Headword(String),
}

impl PrefixRow {
    fn into_hit(self) -> Option<KeyHit> {
        match self {
            PrefixRow::Hit(h) => h,
            PrefixRow::Headword(_) => None,
        }
    }
}

fn row_to_hit(r: &rusqlite::Row<'_>) -> rusqlite::Result<Option<KeyHit>> {
    let kind: i64 = r.get(1)?;
    let Some(kind) = KeyKind::from_i64(kind) else {
        return Ok(None);
    };
    Ok(Some(KeyHit {
        entry_id: r.get(0)?,
        kind,
        form: r.get(2)?,
        form_tags: r.get(3)?,
    }))
}

fn parse_meta(path: &Path, m: &HashMap<String, String>) -> Result<DictMeta> {
    let req = |k: &str| {
        m.get(k)
            .cloned()
            .ok_or_else(|| CoreError::invalid(path, format!("missing meta '{k}'")))
    };
    let format_version: u32 = req("format_version")?
        .parse()
        .map_err(|_| CoreError::invalid(path, "meta format_version is not a number"))?;
    if format_version != FORMAT_VERSION {
        return Err(CoreError::invalid(
            path,
            format!(
                "unsupported format_version {format_version} (this build reads {FORMAT_VERSION})"
            ),
        ));
    }
    let origin_s = req("origin")?;
    let origin = Origin::parse(&origin_s)
        .ok_or_else(|| CoreError::invalid(path, format!("unknown origin '{origin_s}'")))?;
    let langs = |k: &str| -> Result<Vec<String>> {
        Ok(req(k)?
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect())
    };
    let input = MetaInput {
        id: req("id")?,
        name: req("name")?,
        version: req("version")?,
        source_langs: langs("source_langs")?,
        target_langs: langs("target_langs")?,
        origin,
        license: m.get("license").cloned(),
        attribution: m.get("attribution").cloned(),
        source_url: m.get("source_url").cloned(),
        built_at: req("built_at")?,
        kind: match m.get("kind") {
            None => DictKind::Dictionary,
            Some(k) => serde_json::from_value(serde_json::Value::String(k.clone()))
                .unwrap_or(DictKind::Other),
        },
    };
    check_meta(path, &input)?;
    let entry_count: u64 = req("entry_count")?
        .parse()
        .map_err(|_| CoreError::invalid(path, "meta entry_count is not a number"))?;
    Ok(DictMeta {
        format_version,
        id: input.id,
        name: input.name,
        version: input.version,
        source_langs: input.source_langs,
        target_langs: input.target_langs,
        origin: input.origin,
        license: input.license,
        attribution: input.attribution,
        source_url: input.source_url,
        entry_count,
        built_at: input.built_at,
        kind: input.kind,
    })
}

/// Full validation before activation (data-model.md §1 "Validation"):
/// known format, required meta, Meta.entry_count matches, SQLite quick_check.
pub fn validate(path: &Path) -> Result<DictMeta> {
    let dict = Ogdict::open(path)?;
    let inv = |e: CoreError| CoreError::invalid(path, e.to_string());
    let actual = dict.entry_count().map_err(inv)?;
    if actual != dict.meta.entry_count {
        return Err(CoreError::invalid(
            path,
            format!(
                "meta entry_count {} but file has {actual} entries",
                dict.meta.entry_count
            ),
        ));
    }
    let check = dict.quick_check().map_err(inv)?;
    if check != "ok" {
        return Err(CoreError::invalid(
            path,
            format!("integrity check: {check}"),
        ));
    }
    Ok(dict.meta.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_pattern() {
        assert!(is_valid_id("cc-cedict"));
        assert!(is_valid_id("ab"));
        assert!(!is_valid_id("a"));
        assert!(!is_valid_id("CC"));
        assert!(!is_valid_id("a_b"));
        assert!(!is_valid_id(&"a".repeat(65)));
    }

    #[test]
    fn upper_bound() {
        assert_eq!(prefix_upper_bound("ab").as_deref(), Some("ac"));
        assert_eq!(prefix_upper_bound("кни").as_deref(), Some("кнй"));
        assert_eq!(prefix_upper_bound(""), None);
        assert_eq!(prefix_upper_bound("a\u{10FFFF}").as_deref(), Some("b"));
    }
}
