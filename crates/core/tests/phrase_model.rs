//! 009 T032: the model part of the phrase finder through `LocalBackend`, with the scripted
//! engine (data-model.md §2 PhraseResult.model; research R7; FR-015).

use std::path::PathBuf;
use std::time::{Duration, Instant};

use offlinegloss_core::api::{ErrorCode, StreamEvent, api_error};
use offlinegloss_core::backend::{Backend, LocalBackend, LocalOptions};
use offlinegloss_core::cancel::CancelFlag;
use offlinegloss_core::llm::LlmError;
use offlinegloss_core::llm::catalog::ModelCatalog;
use offlinegloss_core::phrase::{Kind, Part, PhraseQuery};
use offlinegloss_core::settings::Settings;
use offlinegloss_core::test_util::llm::{
    Script, ScriptedLoader, ScriptedTurn, install_test_model, install_test_translation_model,
    model_catalog_json,
};
use offlinegloss_core::test_util::{TestData, install_phrase_fixtures};

const ANSWER: &str = r#"{"results":[{"kind":"phrasing","text":"begin again","meaning":"start once more","register":"neutral","example":"We had to begin again."},{"kind":"idiom","text":"start from scratch","meaning":"begin with nothing","register":"informal","example":"We started from scratch."},{"kind":"phrasal_verb","text":"reboot","meaning":"start again","register":"neutral","example":"Reboot the plan."},{"kind":"saying","text":"Rome was not built in a day.","meaning":"big things take time","register":"neutral","example":"Be patient: Rome was not built in a day."}]}"#;

struct Env {
    data: TestData,
    config: PathBuf,
}

impl Env {
    fn new() -> Self {
        let data = TestData::new();
        install_phrase_fixtures(&data.paths).unwrap();
        let config = data.dir.path().join("config.toml");
        Self { data, config }
    }

    fn backend(&self, loader: &ScriptedLoader) -> LocalBackend {
        LocalBackend::new(
            self.data.paths.clone(),
            Settings::load(&self.config).unwrap(),
            ModelCatalog::parse(&model_catalog_json(&[])).unwrap(),
            Box::new(loader.clone()),
            LocalOptions::default(),
        )
    }
}

fn query(text: &str) -> PhraseQuery {
    let mut q = PhraseQuery::new(text);
    q.parts = vec![Part::Model];
    q
}

#[test]
fn ideas_are_checked_with_meta_and_status_events() {
    let env = Env::new();
    install_test_model(&env.data.paths, &env.config, "gen");
    let loader = ScriptedLoader::new(Script::turns(vec![ScriptedTurn::text(&[ANSWER])]));
    let b = env.backend(&loader);
    let mut events = Vec::new();
    let r = b
        .phrase_model(
            &query("start again from the beginning"),
            &CancelFlag::new(),
            &mut |ev| events.push(ev),
        )
        .unwrap();
    assert!(matches!(events.first(), Some(StreamEvent::Meta(m)) if m.model == "gen"));
    assert!(events.iter().any(|e| matches!(e, StreamEvent::Status(_))));
    let kinds: Vec<_> = r.groups.iter().map(|g| g.kind).collect();
    // "reboot" is no phrasal verb; the invented saying is dropped.
    assert_eq!(kinds, [Kind::Phrasing, Kind::Idiom]);
    assert_eq!(r.groups[0].results.len(), 2);
    let idiom = &r.groups[1].results[0];
    assert_eq!(
        (idiom.text.as_str(), idiom.confirmed),
        ("start from scratch", Some(true))
    );
    assert_eq!(
        (r.model.id.as_str(), r.model.reason.as_str()),
        ("gen", "active")
    );
    assert!(r.model.error.is_none());
}

#[test]
fn only_the_asked_kinds_are_requested() {
    let env = Env::new();
    install_test_model(&env.data.paths, &env.config, "gen");
    let loader = ScriptedLoader::new(Script::turns(vec![ScriptedTurn::text(&[ANSWER])]));
    let b = env.backend(&loader);
    let mut q = query("start again");
    q.kinds = vec![Kind::Idiom];
    let r = b.phrase_model(&q, &CancelFlag::new(), &mut |_| {}).unwrap();
    let kinds: Vec<_> = r.groups.iter().map(|g| g.kind).collect();
    assert_eq!(kinds, [Kind::Idiom]);
    let asked = loader.requests();
    let grammar = asked[0].grammar.as_deref().unwrap();
    assert!(
        grammar.contains("idiom") && !grammar.contains("saying"),
        "{grammar}"
    );
}

#[test]
fn an_unreadable_answer_is_an_error() {
    let env = Env::new();
    install_test_model(&env.data.paths, &env.config, "gen");
    let loader = ScriptedLoader::new(Script {
        fallback: Some(ScriptedTurn::text(&["no json here"])),
        ..Script::default()
    });
    let e = env
        .backend(&loader)
        .phrase_model(&query("be busy"), &CancelFlag::new(), &mut |_| {})
        .unwrap_err();
    assert!(matches!(e, LlmError::InvalidOutput { .. }), "{e}");
    // Asked twice, like the writing check.
    assert_eq!(loader.requests().len(), 2);
}

#[test]
fn cancelling_returns_at_once() {
    let env = Env::new();
    install_test_model(&env.data.paths, &env.config, "gen");
    let loader = ScriptedLoader::new(Script {
        fallback: Some(ScriptedTurn::slow(&["{", "\"results\"", ":[", "]}"], 300)),
        ..Script::default()
    });
    let b = env.backend(&loader);
    let cancel = CancelFlag::new();
    let c = cancel.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        c.cancel();
    });
    let started = Instant::now();
    let e = b
        .phrase_model(&query("be busy"), &cancel, &mut |_| {})
        .unwrap_err();
    assert!(matches!(e, LlmError::Cancelled), "{e}");
    assert!(started.elapsed() < Duration::from_millis(700));
}

#[test]
fn a_translation_only_model_is_refused() {
    let env = Env::new();
    install_test_translation_model(&env.data.paths, &env.config, "mt");
    let loader = ScriptedLoader::new(Script::turns(vec![ScriptedTurn::text(&[ANSWER])]));
    let b = env.backend(&loader);
    let mut q = query("be busy");
    let e = b
        .phrase_model(&q, &CancelFlag::new(), &mut |_| {})
        .unwrap_err();
    assert_eq!(api_error(&e).code, ErrorCode::ModelNeeded, "{e}");
    q.model = Some("mt".into());
    let e = b
        .phrase_model(&q, &CancelFlag::new(), &mut |_| {})
        .unwrap_err();
    assert_eq!(api_error(&e).code, ErrorCode::ModelNeeded, "{e}");
    assert!(loader.loads().is_empty());
}

#[test]
fn wrong_queries_are_refused_before_loading() {
    let env = Env::new();
    install_test_model(&env.data.paths, &env.config, "gen");
    let loader = ScriptedLoader::new(Script::turns(vec![ScriptedTurn::text(&[ANSWER])]));
    let b = env.backend(&loader);
    let mut q = query("");
    let e = b
        .phrase_model(&q, &CancelFlag::new(), &mut |_| {})
        .unwrap_err();
    assert_eq!(api_error(&e).code, ErrorCode::InvalidInput);
    q.query = "start".into();
    q.kinds = vec![Kind::Synonym];
    let e = b
        .phrase_model(&q, &CancelFlag::new(), &mut |_| {})
        .unwrap_err();
    assert_eq!(api_error(&e).code, ErrorCode::InvalidInput);
    assert!(loader.loads().is_empty());
}

#[test]
fn a_sentence_asks_for_replacements() {
    let env = Env::new();
    install_test_model(&env.data.paths, &env.config, "gen");
    let answer = r#"{"results":[{"text":"deal with","register":"neutral","sentence":"We need to deal with the billing problem."},{"text":"tackle","register":"neutral","sentence":"We must tackle the billing problem."}]}"#;
    let loader = ScriptedLoader::new(Script::turns(vec![ScriptedTurn::text(&[answer])]));
    let b = env.backend(&loader);
    let mut q = query("address");
    q.sentence = Some("We need to address the billing problem.".into());
    let r = b.phrase_model(&q, &CancelFlag::new(), &mut |_| {}).unwrap();
    assert_eq!(r.groups.len(), 1);
    let g = &r.groups[0];
    assert_eq!(g.kind, Kind::Phrasing);
    let got: Vec<_> = g
        .results
        .iter()
        .map(|i| (i.text.as_str(), i.sentence.as_deref()))
        .collect();
    assert_eq!(
        got,
        [(
            "deal with",
            Some("We need to deal with the billing problem.")
        )]
    );
    let asked = loader.requests();
    let grammar = asked[0].grammar.as_deref().unwrap();
    assert!(
        grammar.contains("sentence") && !grammar.contains("idiom"),
        "{grammar}"
    );
    // Only model kinds other than phrasing: nothing to ask.
    q.kinds = vec![Kind::Idiom];
    let e = b
        .phrase_model(&q, &CancelFlag::new(), &mut |_| {})
        .unwrap_err();
    assert_eq!(api_error(&e).code, ErrorCode::InvalidInput);
}
