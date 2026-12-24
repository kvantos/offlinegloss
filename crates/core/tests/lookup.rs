//! T025/T026: lookup ranking and suggest against fixture dictionaries
//! (spec US1 scenarios 1.1–1.6, FR-002..FR-006).

use offlinegloss_core::CoreError;
use offlinegloss_core::dict::lookup::{lookup, suggest};
use offlinegloss_core::dict::registry::{OpenDict, open_enabled};
use offlinegloss_core::dict::{LookupQuery, LookupResult, MatchKind};
use offlinegloss_core::lang::Lang;
use offlinegloss_core::test_util::TestData;

fn dicts(t: &TestData) -> Vec<OpenDict> {
    open_enabled(&t.db(), &t.paths, &[]).unwrap()
}

fn look(d: &[OpenDict], text: &str) -> LookupResult {
    lookup(d, &LookupQuery::new(text)).unwrap()
}

fn headwords(r: &LookupResult) -> Vec<&str> {
    r.hits.iter().map(|h| h.entry.headword.as_str()).collect()
}

#[test]
fn s1_1_exact_chinese() {
    let t = TestData::with_fixtures();
    let r = look(&dicts(&t), "图书馆");
    assert_eq!(r.detected_lang, Some(Lang::Zh));
    let h = &r.hits[0];
    assert_eq!(h.entry.headword, "图书馆");
    assert_eq!(h.entry.pron.as_deref(), Some("tú shū guǎn"));
    assert_eq!(h.matched, MatchKind::Exact);
    assert_eq!(h.dict_id, "test-zh-en");
}

#[test]
fn s1_2_inflected_form_to_lemma() {
    let t = TestData::with_fixtures();
    let r = look(&dicts(&t), "книгами");
    assert_eq!(headwords(&r), vec!["книга"]);
    assert_eq!(
        r.hits[0].matched,
        MatchKind::Form {
            form: "книгами".into(),
            tags: Some("instrumental plural".into())
        }
    );
}

#[test]
fn form_with_several_readings_merges_tags() {
    let t = TestData::with_fixtures();
    let r = look(&dicts(&t), "книги");
    assert_eq!(headwords(&r), vec!["книга"]);
    assert_eq!(
        r.hits[0].matched,
        MatchKind::Form {
            form: "книги".into(),
            tags: Some("genitive singular; nominative plural".into())
        }
    );
}

#[test]
fn s1_3_pinyin_with_and_without_tones() {
    let t = TestData::with_fixtures();
    let d = dicts(&t);
    for q in ["tushuguan", "tu2 shu1 guan3", "tú shū guǎn"] {
        let r = look(&d, q);
        let pos = r.hits.iter().position(|h| h.entry.headword == "图书馆");
        assert!(pos.is_some_and(|p| p < 5), "{q}: {:?}", headwords(&r));
        assert_eq!(r.hits[pos.unwrap()].matched, MatchKind::Pinyin);
    }
}

#[test]
fn pinyin_umlaut_spellings() {
    let t = TestData::with_fixtures();
    let d = dicts(&t);
    for q in ["lv", "lü", "lu:4", "lǜ"] {
        assert_eq!(headwords(&look(&d, q)), vec!["绿"], "{q}");
    }
}

#[test]
fn s1_4_traditional_variant() {
    let t = TestData::with_fixtures();
    let r = look(&dicts(&t), "圖書館");
    assert_eq!(r.hits[0].entry.headword, "图书馆");
    assert_eq!(r.hits[0].matched, MatchKind::Variant);
}

#[test]
fn s1_5_yo_case_and_stress_insensitive() {
    let t = TestData::with_fixtures();
    let d = dicts(&t);
    for q in ["ёлка", "елка", "ЁЛКА"] {
        let r = look(&d, q);
        assert_eq!(headwords(&r), vec!["ёлка"], "{q}");
    }
    assert_eq!(look(&d, "ёлка").hits[0].matched, MatchKind::Exact);
    assert_eq!(look(&d, "ЁЛКА").hits[0].matched, MatchKind::Normalized);
    let r = look(&d, "кни́га");
    assert_eq!(headwords(&r), vec!["книга"]);
    assert_eq!(r.hits[0].matched, MatchKind::Normalized);
}

#[test]
fn ambiguous_form_shows_all_lemmas() {
    let t = TestData::with_fixtures();
    let r = look(&dicts(&t), "стали");
    let mut hw = headwords(&r);
    hw.sort();
    assert_eq!(hw, vec!["сталь", "стать"]);
}

#[test]
fn s1_6_not_found_suggests_by_shortening() {
    let t = TestData::with_fixtures();
    let d = dicts(&t);
    let r = look(&d, "библиотекарша");
    assert!(r.hits.is_empty());
    assert_eq!(r.suggestions, vec!["библиотекарь"]);
    // Typo in the last letter: longest matching part is "книг".
    let r = look(&d, "книгв");
    assert!(r.hits.is_empty());
    assert_eq!(r.suggestions, vec!["книга"]);
}

#[test]
fn not_found_without_any_similar_word() {
    let t = TestData::with_fixtures();
    let r = look(&dicts(&t), "zzzqqq");
    assert!(r.hits.is_empty());
    assert!(r.suggestions.is_empty());
}

#[test]
fn prefix_tier_only_when_nothing_better() {
    let t = TestData::with_fixtures();
    let d = dicts(&t);
    let r = look(&d, "библиотек");
    assert!(!r.hits.is_empty());
    assert!(r.hits.iter().all(|h| h.matched == MatchKind::Prefix));
    assert!(headwords(&r).contains(&"библиотека"));
    // "图书" matches exactly, so "图书馆"/"图书馆员" must not appear as prefix hits.
    let r = look(&d, "图书");
    assert_eq!(headwords(&r), vec!["图书"]);
}

#[test]
fn ranking_exact_before_pinyin_and_latin_searches_both() {
    let t = TestData::with_fixtures();
    let r = look(&dicts(&t), "tan");
    // Grouped by dictionary order: zh-en (pinyin 谈) comes before en (exact "tan").
    assert_eq!(headwords(&r), vec!["谈", "tan"]);
    assert_eq!(r.hits[0].matched, MatchKind::Pinyin);
    assert_eq!(r.hits[1].matched, MatchKind::Exact);
    assert_eq!(r.detected_lang, Some(Lang::En));
}

#[test]
fn latin_diacritics_normalized() {
    let t = TestData::with_fixtures();
    let d = dicts(&t);
    assert_eq!(look(&d, "résumé").hits[0].matched, MatchKind::Exact);
    assert_eq!(look(&d, "resume").hits[0].entry.headword, "résumé");
}

#[test]
fn lang_override_restricts_dictionaries() {
    let t = TestData::with_fixtures();
    let mut q = LookupQuery::new("tan");
    q.lang = Some(Lang::En);
    let r = lookup(&dicts(&t), &q).unwrap();
    assert_eq!(headwords(&r), vec!["tan"]);
}

#[test]
fn dict_filter_and_limit() {
    let t = TestData::with_fixtures();
    let d = open_enabled(&t.db(), &t.paths, &["test-en".into()]).unwrap();
    assert_eq!(d.len(), 1);
    assert!(look(&d, "книга").hits.is_empty());

    let all = dicts(&t);
    let mut q = LookupQuery::new("кни");
    q.limit = 1;
    assert_eq!(lookup(&all, &q).unwrap().hits.len(), 1);
}

#[test]
fn disabled_dictionary_is_skipped() {
    let t = TestData::with_fixtures();
    t.db()
        .conn()
        .execute(
            "UPDATE dictionaries SET enabled = 0 WHERE id = 'test-zh-en'",
            [],
        )
        .unwrap();
    assert!(look(&dicts(&t), "图书馆").hits.is_empty());
}

#[test]
fn empty_query_is_invalid() {
    let t = TestData::with_fixtures();
    let err = lookup(&dicts(&t), &LookupQuery::new("   ")).unwrap_err();
    assert!(matches!(err, CoreError::InvalidInput(_)));
}

#[test]
fn json_shape_matches_contract() {
    let t = TestData::with_fixtures();
    let v = serde_json::to_value(look(&dicts(&t), "книгами")).unwrap();
    assert_eq!(v["query"], "книгами");
    assert_eq!(v["detected_lang"], "ru");
    let hit = &v["hits"][0];
    assert_eq!(hit["dict_id"], "test-ru-en");
    assert_eq!(hit["matched"]["kind"], "form");
    assert_eq!(hit["matched"]["form"], "книгами");
    assert_eq!(hit["entry"]["body"]["format"], "structured");
    assert_eq!(hit["entry"]["body"]["senses"][0]["gloss"], "book");
    assert_eq!(v["suggestions"], serde_json::json!([]));
}

// T026: suggest

#[test]
fn suggest_cyrillic_prefix() {
    let t = TestData::with_fixtures();
    let s = suggest(&dicts(&t), "кни", None, 10).unwrap();
    assert_eq!(s, vec!["книга", "книжка"]);
}

#[test]
fn suggest_han_prefix_and_limit() {
    let t = TestData::with_fixtures();
    let d = dicts(&t);
    assert_eq!(
        suggest(&d, "图书", None, 10).unwrap(),
        vec!["图书", "图书馆", "图书馆员"]
    );
    assert_eq!(suggest(&d, "图书", None, 2).unwrap().len(), 2);
}

#[test]
fn suggest_pinyin_prefix() {
    let t = TestData::with_fixtures();
    let s = suggest(&dicts(&t), "tushu", None, 10).unwrap();
    assert_eq!(s, vec!["图书", "图书馆", "图书馆员"]);
}

#[test]
fn suggest_excludes_inflected_forms_and_handles_no_match() {
    let t = TestData::with_fixtures();
    let d = dicts(&t);
    // "книгам" is only a prefix of the form "книгами", not of a headword.
    assert!(suggest(&d, "книгам", None, 10).unwrap().is_empty());
    assert!(suggest(&d, "щщщ", None, 10).unwrap().is_empty());
}

// 009 T006: thesauri are not dictionaries (specs/009-phrase-finder data-model.md §3 Meta.kind).

#[test]
fn lookup_skips_thesauri() {
    use offlinegloss_core::dict::ogdict::DictKind;
    use offlinegloss_core::dict::registry::open_enabled_kind;
    use offlinegloss_core::test_util::fixture_thesaurus_en;

    let t = TestData::with_fixtures();
    fixture_thesaurus_en(&t.paths).unwrap();
    let dicts = open_enabled(&t.db(), &t.paths, &[]).unwrap();
    assert!(dicts.iter().all(|d| d.id != "test-thesaurus-en"));
    let r = offlinegloss_core::dict::lookup::lookup(&dicts, &LookupQuery::new("issue")).unwrap();
    assert!(r.hits.iter().all(|h| h.dict_id != "test-thesaurus-en"));

    let thes = open_enabled_kind(&t.db(), &t.paths, &[], DictKind::Thesaurus).unwrap();
    assert_eq!(thes.len(), 1);
    assert_eq!(thes[0].id, "test-thesaurus-en");
}
