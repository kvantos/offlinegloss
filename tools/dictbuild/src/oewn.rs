//! Thesaurus builder: Open English WordNet (WN-LMF XML) with inflected forms and register
//! marks from the English Wiktionary extract (specs/009-phrase-finder research R1–R3).
//!
//! One entry per lemma and word class; senses in WordNet's order with the synset's
//! definition, examples, and the other lemmas of the synset as synonyms (in the synset's
//! `members` order). A synonym gets a register mark only when every sense Wiktionary lists
//! for the word in that word class agrees, or when WordNet marks the sense as a
//! colloquialism, derogation or archaism.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::io::BufRead;

use anyhow::{Context, bail};
use offlinegloss_core::dict::ogdict::KeySpec;
use offlinegloss_core::dict::{Entry, EntryBody, Example, Sense, Synonym};
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};
use serde::Deserialize;

use crate::cedict::Converted;
use crate::wiktextract::SKIP_FORM_TAGS;

/// At most this many examples per sense, as for dictionaries.
const MAX_EXAMPLES: usize = 3;

/// A lexical entry of WN-LMF.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LexEntry {
    pub id: String,
    pub lemma: String,
    /// WordNet's letter: n, v, a, s, r.
    pub pos: String,
    pub forms: Vec<String>,
    pub senses: Vec<LexSense>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct LexSense {
    pub synset: String,
    /// Targets of `exemplifies` relations (usage domains such as colloquialism).
    pub marks: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Synset {
    pub definition: String,
    pub examples: Vec<String>,
    /// Entry ids in WordNet's order.
    pub members: Vec<String>,
    pub marks: Vec<String>,
}

#[derive(Debug, Default)]
pub struct Lmf {
    pub entries: Vec<LexEntry>,
    pub synsets: HashMap<String, Synset>,
}

fn attr(e: &BytesStart<'_>, name: &str) -> anyhow::Result<Option<String>> {
    for a in e.attributes() {
        let a = a?;
        if a.key.as_ref() == name {
            return Ok(Some(
                a.normalized_value(quick_xml::XmlVersion::Implicit1_0)?
                    .into_owned(),
            ));
        }
    }
    Ok(None)
}

/// Reads a WN-LMF document.
pub fn read_lmf(input: impl BufRead) -> anyhow::Result<Lmf> {
    let mut reader = Reader::from_reader(input);
    let mut buf = Vec::new();
    let mut lmf = Lmf::default();
    let mut entry: Option<LexEntry> = None;
    let mut synset: Option<(String, Synset)> = None;
    // Text being collected for a Definition or Example element.
    let mut text: Option<String> = None;
    loop {
        let ev = reader
            .read_event_into(&mut buf)
            .with_context(|| format!("XML error at byte {}", reader.buffer_position()))?;
        match ev {
            Event::Eof => break,
            Event::Start(e) | Event::Empty(e) => match e.local_name().as_ref() {
                "LexicalEntry" => {
                    entry = Some(LexEntry {
                        id: attr(&e, "id")?.unwrap_or_default(),
                        ..Default::default()
                    });
                }
                "Lemma" => {
                    if let Some(en) = entry.as_mut() {
                        en.lemma = attr(&e, "writtenForm")?.unwrap_or_default();
                        en.pos = attr(&e, "partOfSpeech")?.unwrap_or_default();
                    }
                }
                "Form" => {
                    if let (Some(en), Some(f)) = (entry.as_mut(), attr(&e, "writtenForm")?) {
                        en.forms.push(f);
                    }
                }
                "Sense" => {
                    if let Some(en) = entry.as_mut() {
                        en.senses.push(LexSense {
                            synset: attr(&e, "synset")?.unwrap_or_default(),
                            marks: Vec::new(),
                        });
                    }
                }
                "SenseRelation" => {
                    if attr(&e, "relType")?.as_deref() == Some("exemplifies")
                        && let (Some(en), Some(t)) = (entry.as_mut(), attr(&e, "target")?)
                        && let Some(s) = en.senses.last_mut()
                    {
                        s.marks.push(t);
                    }
                }
                "Synset" => {
                    let id = attr(&e, "id")?.unwrap_or_default();
                    let members = attr(&e, "members")?
                        .unwrap_or_default()
                        .split_whitespace()
                        .map(str::to_owned)
                        .collect();
                    synset = Some((
                        id,
                        Synset {
                            members,
                            ..Default::default()
                        },
                    ));
                }
                "SynsetRelation" => {
                    if attr(&e, "relType")?.as_deref() == Some("exemplifies")
                        && let (Some((_, s)), Some(t)) = (synset.as_mut(), attr(&e, "target")?)
                    {
                        s.marks.push(t);
                    }
                }
                "Definition" | "Example" if synset.is_some() => text = Some(String::new()),
                _ => {}
            },
            Event::Text(t) => {
                if let Some(s) = text.as_mut() {
                    s.push_str(&t.xml10_content());
                }
            }
            Event::CData(t) => {
                if let Some(s) = text.as_mut() {
                    s.push_str(&t);
                }
            }
            Event::GeneralRef(r) => {
                if let Some(s) = text.as_mut() {
                    if let Some(c) = r.resolve_char_ref()? {
                        s.push(c);
                    } else if let Some(v) = quick_xml::escape::resolve_xml_entity(&r) {
                        s.push_str(v);
                    } else {
                        bail!("unknown entity &{};", &*r);
                    }
                }
            }
            Event::End(e) => match e.local_name().as_ref() {
                "LexicalEntry" => {
                    if let Some(en) = entry.take()
                        && !en.lemma.is_empty()
                    {
                        lmf.entries.push(en);
                    }
                }
                "Synset" => {
                    if let Some((id, s)) = synset.take() {
                        lmf.synsets.insert(id, s);
                    }
                }
                "Definition" => {
                    if let (Some((_, s)), Some(t)) = (synset.as_mut(), text.take()) {
                        s.definition = t.trim().to_owned();
                    }
                }
                "Example" => {
                    if let (Some((_, s)), Some(t)) = (synset.as_mut(), text.take()) {
                        let t = t.trim();
                        if !t.is_empty() {
                            s.examples.push(t.to_owned());
                        }
                    }
                }
                _ => {}
            },
            _ => {}
        }
        buf.clear();
    }
    Ok(lmf)
}

/// WordNet's word class letter as the word of `Entries.pos` (adjective satellites are
/// adjectives).
pub fn pos_word(letter: &str) -> &'static str {
    match letter {
        "n" => "noun",
        "v" => "verb",
        "a" | "s" => "adj",
        "r" => "adv",
        _ => "other",
    }
}

/// What the Wiktionary extract says about one word in one word class.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WiktInfo {
    /// Inflected forms with their tags, in source order.
    pub forms: Vec<(String, String)>,
    /// Register marks of each sense (empty set = no mark).
    pub senses: Vec<BTreeSet<&'static str>>,
}

impl WiktInfo {
    /// The marks every sense carries (research S1: the strict rule).
    pub fn agreed(&self) -> BTreeSet<&'static str> {
        let mut it = self.senses.iter();
        let Some(first) = it.next() else {
            return BTreeSet::new();
        };
        it.fold(first.clone(), |acc, s| {
            acc.intersection(s).copied().collect()
        })
    }
}

/// What Wiktionary says, by `(word, word class)`.
pub type WiktMap = HashMap<(String, String), WiktInfo>;

/// Wiktionary sense tags mapped to the marks of a synonym.
fn mark_of(tag: &str) -> Option<&'static str> {
    Some(match tag {
        "informal" | "colloquial" | "slang" => "informal",
        "formal" => "formal",
        "vulgar" | "offensive" | "derogatory" => "offensive",
        "archaic" | "obsolete" | "dated" => "dated",
        _ => return None,
    })
}

#[derive(Deserialize)]
struct WRecord {
    word: Option<String>,
    lang_code: Option<String>,
    pos: Option<String>,
    #[serde(default)]
    forms: Vec<WForm>,
    #[serde(default)]
    senses: Vec<WSense>,
}

#[derive(Deserialize)]
struct WForm {
    form: String,
    #[serde(default)]
    tags: Vec<String>,
}

#[derive(Deserialize)]
struct WSense {
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    glosses: Vec<String>,
}

/// Reads the English entries of a wiktextract JSONL file for the `(word, pos)` pairs in
/// `wanted`. Malformed lines are skipped and counted.
pub fn scan_wiktionary(
    input: impl BufRead,
    wanted: &HashSet<(String, String)>,
) -> anyhow::Result<(WiktMap, u64)> {
    let mut out = WiktMap::new();
    let mut bad = 0;
    for line in input.lines() {
        let line = line?;
        if !line.contains("\"lang_code\": \"en\"") && !line.contains("\"lang_code\":\"en\"") {
            continue;
        }
        let Ok(r) = serde_json::from_str::<WRecord>(&line) else {
            bad += 1;
            continue;
        };
        if r.lang_code.as_deref() != Some("en") {
            continue;
        }
        let (Some(word), Some(pos)) = (r.word, r.pos) else {
            continue;
        };
        let key = (word, pos);
        if !wanted.contains(&key) {
            continue;
        }
        let info = out.entry(key.clone()).or_default();
        for f in r.forms {
            let form = f.form.trim();
            if form.is_empty()
                || form == "-"
                || form == key.0
                || f.tags.iter().any(|t| SKIP_FORM_TAGS.contains(&t.as_str()))
            {
                continue;
            }
            let pair = (form.to_owned(), f.tags.join(" "));
            if !info.forms.contains(&pair) {
                info.forms.push(pair);
            }
        }
        for s in r.senses {
            if s.glosses.is_empty() || s.tags.iter().any(|t| t == "form-of" || t == "alt-of") {
                continue;
            }
            info.senses
                .push(s.tags.iter().filter_map(|t| mark_of(t)).collect());
        }
    }
    Ok((out, bad))
}

/// The `(lemma, pos word)` pairs of `lmf`, for [`scan_wiktionary`].
pub fn wanted(lmf: &Lmf) -> HashSet<(String, String)> {
    lmf.entries
        .iter()
        .map(|e| (e.lemma.clone(), pos_word(&e.pos).to_owned()))
        .collect()
}

/// Synsets that stand for a usage mark: members of the synsets of these lemmas.
fn usage_marks(lmf: &Lmf) -> HashMap<String, &'static str> {
    let mut out = HashMap::new();
    for e in &lmf.entries {
        let mark = match (e.lemma.as_str(), e.pos.as_str()) {
            ("colloquialism", "n") => "informal",
            ("derogation" | "depreciation", "n") => "offensive",
            ("archaism" | "archaicism", "n") => "dated",
            _ => continue,
        };
        for s in &e.senses {
            out.insert(s.synset.clone(), mark);
        }
    }
    out
}

/// Builds the entries in source order and passes them to `sink`. Returns the number of
/// entries.
pub fn convert(
    lmf: &Lmf,
    wikt: &WiktMap,
    mut sink: impl FnMut(Converted) -> anyhow::Result<()>,
) -> anyhow::Result<u64> {
    let by_id: HashMap<&str, &LexEntry> = lmf.entries.iter().map(|e| (e.id.as_str(), e)).collect();
    let usage = usage_marks(lmf);
    // Entries of one lemma and word class, in order of first appearance.
    let mut order: Vec<(String, &'static str)> = Vec::new();
    let mut groups: HashMap<(String, &'static str), Vec<&LexEntry>> = HashMap::new();
    for e in &lmf.entries {
        let key = (e.lemma.clone(), pos_word(&e.pos));
        groups.entry(key.clone()).or_insert_with(|| {
            order.push(key.clone());
            Vec::new()
        });
        groups.get_mut(&key).expect("inserted").push(e);
    }

    let marks_of = |member: &LexEntry, synset_id: &str, synset: &Synset| -> Synonym {
        let pos = pos_word(&member.pos);
        let mut set: BTreeSet<&'static str> = wikt
            .get(&(member.lemma.clone(), pos.to_owned()))
            .map(WiktInfo::agreed)
            .unwrap_or_default();
        let sense_marks = member
            .senses
            .iter()
            .filter(|s| s.synset == synset_id)
            .flat_map(|s| s.marks.iter())
            .chain(synset.marks.iter());
        for m in sense_marks {
            if let Some(mark) = usage.get(m) {
                set.insert(mark);
            }
        }
        let r = ["informal", "formal"]
            .into_iter()
            .find(|r| set.contains(r))
            .map(str::to_owned);
        let l = ["dated", "offensive"]
            .into_iter()
            .filter(|l| set.contains(l))
            .map(str::to_owned)
            .collect();
        Synonym {
            w: member.lemma.clone(),
            r,
            l,
        }
    };

    let mut n = 0;
    for key in order {
        let entries = &groups[&key];
        let lemma = &key.0;
        let mut senses = Vec::new();
        for e in entries {
            for s in &e.senses {
                let Some(syn) = lmf.synsets.get(&s.synset) else {
                    continue;
                };
                let mut seen: HashSet<&str> = HashSet::from([lemma.as_str()]);
                let synonyms = syn
                    .members
                    .iter()
                    .filter_map(|id| by_id.get(id.as_str()))
                    .filter(|m| seen.insert(m.lemma.as_str()))
                    .map(|m| marks_of(m, &s.synset, syn))
                    .collect();
                senses.push(Sense {
                    gloss: syn.definition.clone(),
                    tags: vec![],
                    examples: syn
                        .examples
                        .iter()
                        .take(MAX_EXAMPLES)
                        .map(|t| Example {
                            text: t.clone(),
                            translation: None,
                        })
                        .collect(),
                    synonyms,
                });
            }
        }
        if senses.is_empty() {
            continue;
        }
        let mut keys = Vec::new();
        let mut seen = HashSet::new();
        for e in entries {
            for f in &e.forms {
                if f != lemma && seen.insert((f.clone(), String::new())) {
                    keys.push(KeySpec::form(f.as_str(), None));
                }
            }
        }
        if let Some(info) = wikt.get(&(lemma.clone(), key.1.to_owned())) {
            for (form, tags) in &info.forms {
                if seen.insert((form.clone(), tags.clone())) {
                    keys.push(KeySpec::form(
                        form.as_str(),
                        (!tags.is_empty()).then_some(tags.as_str()),
                    ));
                }
            }
        }
        let entry = Entry {
            headword: lemma.clone(),
            variants: vec![],
            pron: None,
            pos: Some(key.1.to_owned()),
            body: EntryBody::Structured {
                senses,
                notes: None,
            },
        };
        sink((entry, keys))?;
        n += 1;
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LMF: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<LexicalResource>
  <Lexicon id="oewn" label="Open English Wordnet" language="en" version="2026">
    <LexicalEntry id="oewn-issue-n">
      <Lemma writtenForm="issue" partOfSpeech="n"/>
      <Sense id="s1" synset="oewn-1-n"/>
      <Sense id="s2" synset="oewn-2-n"/>
    </LexicalEntry>
    <LexicalEntry id="oewn-issue-v">
      <Lemma writtenForm="issue" partOfSpeech="v"/>
      <Sense id="s3" synset="oewn-3-v"/>
    </LexicalEntry>
    <LexicalEntry id="oewn-matter-n">
      <Lemma writtenForm="matter" partOfSpeech="n"/>
      <Sense id="s4" synset="oewn-1-n"/>
    </LexicalEntry>
    <LexicalEntry id="oewn-topic-n">
      <Lemma writtenForm="topic" partOfSpeech="n"/>
      <Sense id="s5" synset="oewn-1-n"/>
    </LexicalEntry>
    <LexicalEntry id="oewn-publish-v">
      <Lemma writtenForm="publish" partOfSpeech="v"/>
      <Sense id="s6" synset="oewn-3-v"/>
    </LexicalEntry>
    <LexicalEntry id="oewn-bring_out-v">
      <Lemma writtenForm="bring out" partOfSpeech="v"/>
      <Form writtenForm="brought out"/>
      <Sense id="s7" synset="oewn-3-v">
        <SenseRelation relType="exemplifies" target="oewn-9-n"/>
      </Sense>
    </LexicalEntry>
    <LexicalEntry id="oewn-colloquialism-n">
      <Lemma writtenForm="colloquialism" partOfSpeech="n"/>
      <Sense id="s8" synset="oewn-9-n"/>
    </LexicalEntry>
    <LexicalEntry id="oewn-swell-s">
      <Lemma writtenForm="swell" partOfSpeech="s"/>
      <Sense id="s9" synset="oewn-4-s"/>
    </LexicalEntry>
    <Synset id="oewn-1-n" members="oewn-issue-n oewn-topic-n oewn-matter-n" partOfSpeech="n">
      <Definition>an important question that is in dispute</Definition>
      <Example>the issue of the budget</Example>
    </Synset>
    <Synset id="oewn-2-n" members="oewn-issue-n" partOfSpeech="n">
      <Definition>the act of &apos;providing&apos; &#x2014; an item</Definition>
    </Synset>
    <Synset id="oewn-3-v" members="oewn-issue-v oewn-publish-v oewn-bring_out-v" partOfSpeech="v">
      <Definition>prepare and issue for public distribution</Definition>
    </Synset>
    <Synset id="oewn-4-s" members="oewn-swell-s" partOfSpeech="s">
      <Definition>very good</Definition>
    </Synset>
    <Synset id="oewn-9-n" members="oewn-colloquialism-n" partOfSpeech="n">
      <Definition>a colloquial expression</Definition>
    </Synset>
  </Lexicon>
</LexicalResource>"#;

    fn wikt_lines() -> String {
        [
            r#"{"word":"issue","lang_code":"en","pos":"verb","forms":[{"form":"issues","tags":["present","singular","third-person"]},{"form":"issued","tags":["past"]},{"form":"issue","tags":["canonical"]}],"senses":[{"glosses":["To give out."]}]}"#,
            r#"{"word":"issue","lang_code":"en","pos":"noun","forms":[{"form":"issues","tags":["plural"]}],"senses":[{"glosses":["A matter."]}]}"#,
            r#"{"word":"topic","lang_code":"en","pos":"noun","senses":[{"glosses":["Subject."],"tags":["formal"]},{"glosses":["topic of."],"tags":["form-of"]}]}"#,
            r#"{"word":"matter","lang_code":"en","pos":"noun","senses":[{"glosses":["Stuff."],"tags":["informal"]},{"glosses":["Question."]}]}"#,
            r#"{"word":"publish","lang_code":"de","pos":"verb","senses":[{"glosses":["x"],"tags":["slang"]}]}"#,
            "not json \"lang_code\": \"en\"",
        ]
        .join("\n")
    }

    fn build() -> Vec<Converted> {
        let lmf = read_lmf(LMF.as_bytes()).unwrap();
        let (wikt, bad) = scan_wiktionary(wikt_lines().as_bytes(), &wanted(&lmf)).unwrap();
        assert_eq!(bad, 1);
        let mut out = Vec::new();
        convert(&lmf, &wikt, |c| {
            out.push(c);
            Ok(())
        })
        .unwrap();
        out
    }

    fn senses(e: &Entry) -> &[Sense] {
        let EntryBody::Structured { senses, .. } = &e.body else {
            panic!()
        };
        senses
    }

    #[test]
    fn reads_entries_synsets_and_entities() {
        let lmf = read_lmf(LMF.as_bytes()).unwrap();
        assert_eq!(lmf.entries.len(), 8);
        assert_eq!(lmf.entries[5].forms, ["brought out"]);
        assert_eq!(lmf.entries[5].senses[0].marks, ["oewn-9-n"]);
        assert_eq!(
            lmf.synsets["oewn-2-n"].definition,
            "the act of 'providing' — an item"
        );
        assert_eq!(
            lmf.synsets["oewn-1-n"].examples,
            ["the issue of the budget"]
        );
        assert_eq!(
            lmf.synsets["oewn-1-n"].members,
            ["oewn-issue-n", "oewn-topic-n", "oewn-matter-n"]
        );
    }

    #[test]
    fn one_entry_per_lemma_and_word_class() {
        let out = build();
        let heads: Vec<_> = out
            .iter()
            .map(|(e, _)| (e.headword.as_str(), e.pos.as_deref().unwrap()))
            .collect();
        assert_eq!(
            heads,
            [
                ("issue", "noun"),
                ("issue", "verb"),
                ("matter", "noun"),
                ("topic", "noun"),
                ("publish", "verb"),
                ("bring out", "verb"),
                ("colloquialism", "noun"),
                ("swell", "adj"),
            ]
        );
        let (issue, keys) = &out[0];
        let s = senses(issue);
        assert_eq!(s[0].gloss, "an important question that is in dispute");
        assert_eq!(s[0].examples[0].text, "the issue of the budget");
        // Members' order, without the headword itself.
        let words: Vec<_> = s[0].synonyms.iter().map(|x| x.w.as_str()).collect();
        assert_eq!(words, ["topic", "matter"]);
        // A sense whose synset has only the headword stays, without synonyms.
        assert!(s[1].synonyms.is_empty());
        let forms: Vec<_> = keys
            .iter()
            .map(|k| (k.text.as_str(), k.tags.as_deref()))
            .collect();
        assert_eq!(forms, [("issues", Some("plural"))]);
    }

    #[test]
    fn forms_of_the_same_word_class_only() {
        let out = build();
        let (_, keys) = &out[1];
        let forms: Vec<_> = keys.iter().map(|k| k.text.as_str()).collect();
        assert_eq!(forms, ["issues", "issued"]);
        let (_, keys) = &out[5];
        assert_eq!(keys[0].text, "brought out");
    }

    #[test]
    fn register_only_when_all_senses_agree() {
        let out = build();
        let s = &senses(&out[0].0)[0];
        // "topic": its only current sense is formal (the form-of sense does not count).
        assert_eq!(s.synonyms[0].r.as_deref(), Some("formal"));
        // "matter": one informal sense and one plain one: no mark.
        assert_eq!(s.synonyms[1].r, None);
        // WordNet's colloquialism mark on the sense of "bring out"; "publish" has no
        // English Wiktionary entry here (the German one does not count).
        let v = &senses(&out[1].0)[0];
        assert_eq!(
            (v.synonyms[0].w.as_str(), v.synonyms[0].r.as_deref()),
            ("publish", None)
        );
        assert_eq!(
            (v.synonyms[1].w.as_str(), v.synonyms[1].r.as_deref()),
            ("bring out", Some("informal"))
        );
    }

    #[test]
    fn agreed_marks() {
        let mut i = WiktInfo::default();
        assert!(i.agreed().is_empty());
        i.senses.push(BTreeSet::from(["dated", "informal"]));
        i.senses.push(BTreeSet::from(["dated"]));
        assert_eq!(i.agreed(), BTreeSet::from(["dated"]));
    }
}
