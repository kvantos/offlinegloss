//! 002 T029: `translate` with the scripted engine (contracts/cli.md `translate`, SC-003).

mod common;

use std::time::{Duration, Instant};

use common::{Env, finish, read_until, write_stdin};
use offlinegloss_core::test_util::llm::{Script, ScriptedRule, ScriptedTurn};

fn env_with(turns: Vec<ScriptedTurn>) -> Env {
    let e = Env::with_dicts();
    e.model("tiny");
    e.set_script(&Script::turns(turns));
    e
}

#[test]
fn argument_streams_only_the_translation() {
    let e = env_with(vec![ScriptedTurn::text(&["我在", "图书馆", "读书。"])]);
    let (code, out, err) = e.run(&["translate", "--to", "zh", "Я читаю книгу в библиотеке."]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "我在图书馆读书。\n");
    assert!(err.contains("ru → zh · tiny"), "{err}");
    assert!(err.contains("Loading tiny"), "{err}");
}

#[test]
fn stdin_keeps_paragraph_breaks() {
    let e = env_with(vec![ScriptedTurn::text(&[
        "First paragraph.\n\nSecond paragraph.",
    ])]);
    let (code, out, _) = e.run_with_stdin(
        &["translate", "--to", "en"],
        "Первый абзац.\n\nВторой абзац.",
    );
    assert_eq!(code, 0);
    assert_eq!(out, "First paragraph.\n\nSecond paragraph.\n");
}

#[test]
fn default_target_and_fallback() {
    let e = env_with(vec![]);
    e.config("[model]\nactive = \"tiny\"\n[translate]\ntarget = \"ru\"\n");
    let (_, _, err) = e.run(&["translate", "Hello"]);
    assert!(err.contains("en → ru"), "{err}");
    let (_, _, err) = e.run(&["translate", "Привет"]);
    assert!(
        err.contains("ru → en"),
        "default equals source → English: {err}"
    );
}

#[test]
fn interactive_session_reuses_the_model() {
    let e = Env::with_dicts();
    e.model("tiny");
    e.set_script(&Script {
        rules: vec![
            ScriptedRule {
                contains: "to English".into(),
                seq2seq: false,
                turn: ScriptedTurn::text(&["Hello"]),
            },
            ScriptedRule {
                contains: "to Simplified Chinese".into(),
                seq2seq: false,
                turn: ScriptedTurn::text(&["你好"]),
            },
        ],
        ..Script::default()
    });
    let (code, out, err) = e.run_with_stdin(
        &["translate", "-i"],
        "Привет\n:to zh\nHello\n:from ru\n:from auto\n:bogus\n:quit\nnever\n",
    );
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "Hello\n你好\n");
    assert!(err.contains("ru → en") && err.contains("en → zh"), "{err}");
    assert_eq!(err.matches("Loading tiny").count(), 1, "loaded once: {err}");
    assert!(err.contains("unknown command :bogus"));
}

#[test]
fn json_output() {
    let e = env_with(vec![ScriptedTurn::text(&["你好"])]);
    let (code, v) = e.json(&["translate", "--to", "zh", "Hello"]);
    assert_eq!(code, 0);
    assert_eq!(v["text"], "你好");
    assert_eq!(v["from"], "en");
    assert_eq!(v["to"], "zh");
    assert_eq!(v["detected"], true);
    assert_eq!(v["model"], "tiny");
    assert_eq!(v["parts"], 1);
    assert!(v["ms"].is_u64());
}

#[test]
fn usage_errors_exit_2_without_loading() {
    let e = env_with(vec![]);
    for args in [
        vec!["translate", "--to", "ru", "Привет"],
        vec!["translate", "   "],
        vec!["translate", "--to", "en", "123"],
    ] {
        let (code, out, err) = e.run(&args);
        assert_eq!(code, 2, "{args:?}: {err}");
        assert!(out.is_empty());
        assert!(!err.contains("Loading"), "{args:?} loaded a model: {err}");
    }
    let long = "я".repeat(10_001);
    let (code, _, err) = e.run(&["translate", "--to", "en", &long]);
    assert_eq!(code, 2);
    assert!(err.contains("10000"), "{err}");
    let (_, _, err) = e.run(&["translate", "--to", "ru", "Привет"]);
    assert!(err.contains("source and target are both ru"), "{err}");
}

#[test]
fn no_model_exits_6_and_lookup_still_works() {
    let e = Env::with_dicts();
    let (code, out, err) = e.run(&["translate", "--to", "en", "Привет"]);
    assert_eq!(code, 6, "{err}");
    assert!(out.is_empty());
    assert!(err.contains("needs a language model"), "{err}");
    assert!(err.contains("offlinegloss model catalog"), "{err}");
    let (code, v) = e.json(&["translate", "--to", "en", "Привет"]);
    assert_eq!(code, 6);
    assert_eq!(v["error"]["code"], "model_needed");
    let (code, out, _) = e.run(&["lookup", "книгами"]);
    assert_eq!(code, 0);
    assert!(out.contains("книга"));
}

#[test]
fn unknown_model_option_is_not_found() {
    let e = env_with(vec![]);
    let (code, _, err) = e.run(&["translate", "--model", "nope", "--to", "en", "Привет"]);
    assert_eq!(code, 1, "{err}");
}

#[cfg(unix)]
#[test]
fn ctrl_c_stops_within_a_second() {
    let e = env_with(vec![ScriptedTurn::slow(
        &[
            "One ", "two ", "three ", "four ", "five ", "six ", "seven ", "eight",
        ],
        300,
    )]);
    let mut child = e.spawn(&["translate", "--to", "en", "Раз два три четыре пять шесть."]);
    let seen = read_until(&mut child, "two ");
    let t = Instant::now();
    common::interrupt(&child);
    let (code, rest, err) = finish(child);
    assert!(
        t.elapsed() < Duration::from_secs(1),
        "took {:?}",
        t.elapsed()
    );
    assert_eq!(code, 130, "{err}");
    assert!(err.contains("[cancelled]"), "{err}");
    let all = seen + &rest;
    assert!(all.starts_with("One two "), "partial text stays: {all}");
    assert!(!all.contains("eight"));

    // The tool is usable again at once, and nothing was saved to history.
    let (code, out, _) = e.run(&["history", "list"]);
    assert_eq!(code, 0);
    assert!(!out.contains("Раз"), "{out}");
}

#[cfg(unix)]
#[test]
fn ctrl_c_while_waiting_for_input_exits_at_once() {
    let e = env_with(vec![ScriptedTurn::text(&["Hi"])]);
    let mut child = e.spawn(&["translate", "-i", "--to", "en"]);
    write_stdin(&mut child, "Привет\n");
    read_until(&mut child, "Hi");
    // "Hi" is printed while the request is still running (a Ctrl-C then only cancels it);
    // the answer to `:unload` comes after it, from a session that waits for input again.
    write_stdin(&mut child, ":unload\n");
    let mut line = String::new();
    let mut err = std::io::BufReader::new(child.stderr.as_mut().unwrap());
    while !line.contains("Model unloaded.") {
        line.clear();
        let n = std::io::BufRead::read_line(&mut err, &mut line).unwrap();
        assert!(n > 0, "the session ended");
    }
    // `wait` closes the input it finds, and the end of the input is a normal exit.
    let input = child.stdin.take();
    let t = Instant::now();
    common::interrupt(&child);
    let status = child.wait().unwrap();
    drop(input);
    assert!(t.elapsed() < Duration::from_secs(1));
    assert_eq!(status.code(), Some(130));
}

#[cfg(unix)]
#[test]
fn second_ctrl_c_exits_immediately() {
    // A slow load: the first Ctrl-C asks it to stop, the second exits without waiting.
    let e = env_with(vec![]);
    e.set_script(&Script {
        load: Some(offlinegloss_core::test_util::llm::ScriptedLoad {
            steps: 1,
            delay_ms: 60_000,
        }),
        ..Script::default()
    });
    let child = e.spawn(&["translate", "--to", "en", "Привет"]);
    std::thread::sleep(Duration::from_millis(300));
    common::interrupt(&child);
    std::thread::sleep(Duration::from_millis(50));
    common::interrupt(&child);
    let t = Instant::now();
    let (code, _, _) = finish(child);
    assert!(t.elapsed() < Duration::from_secs(1));
    assert_eq!(code, 130);
}

// ------------------------------------------------------------------ Story 3 (T057)

fn interactive_env() -> Env {
    let e = Env::with_dicts();
    e.model("tiny");
    e.set_script(&Script {
        fallback: Some(ScriptedTurn::text(&["ok"])),
        ..Script::default()
    });
    e
}

#[test]
fn idle_session_unloads_and_reloads() {
    let e = interactive_env();
    e.config("[model]\nactive = \"tiny\"\nidle_unload_secs = 1\n");
    let mut child = e.spawn(&["translate", "-i", "--to", "en"]);
    write_stdin(&mut child, "Привет\n");
    read_until(&mut child, "ok\n");
    std::thread::sleep(Duration::from_millis(1600));
    write_stdin(&mut child, "Пока\n");
    read_until(&mut child, "ok\n");
    write_stdin(&mut child, ":quit\n");
    let (code, _, err) = finish(child);
    assert_eq!(code, 0, "{err}");
    assert_eq!(err.matches("Loading tiny").count(), 2, "{err}");
    assert!(
        err.contains("Model unloaded after 1 s without a request."),
        "{err}"
    );
}

#[test]
fn unload_command_frees_and_next_line_reloads() {
    let e = interactive_env();
    let (code, out, err) = e.run_with_stdin(
        &["translate", "-i", "--to", "en"],
        "Привет\n:unload\nПока\nЕщё\n",
    );
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "ok\nok\nok\n");
    assert!(err.contains("Model unloaded."), "{err}");
    assert_eq!(err.matches("Loading tiny").count(), 2, "{err}");
}

// ------------------------------------------------------------------ 007 Story 2 (T031)

mod story2_007 {
    use super::*;
    use offlinegloss_core::test_util::llm::ScriptedRule;

    fn two_model_env() -> Env {
        let e = Env::with_dicts();
        e.model("gen").translation_model("transl");
        e.set_script(&Script {
            rules: vec![
                ScriptedRule {
                    contains: "<2en>".into(),
                    seq2seq: true,
                    turn: ScriptedTurn::text(&[" I read&#39;s."]),
                },
                ScriptedRule {
                    contains: "Я читаю.".into(),
                    seq2seq: false,
                    turn: ScriptedTurn::text(&["From the general model."]),
                },
            ],
            ..Script::default()
        });
        e
    }

    #[test]
    fn translation_uses_the_translation_model() {
        let e = two_model_env();
        let (code, out, err) = e.run(&["translate", "--to", "en", "Я читаю."]);
        assert_eq!(code, 0, "{err}");
        assert_eq!(out, "I read's.\n");
        assert!(err.contains("ru → en · transl"), "{err}");
        let (_, v) = e.json(&["translate", "--to", "en", "Я читаю."]);
        assert_eq!(v["model"], "transl");
        assert_eq!(v["model_reason"], "translate");
        let (_, h) = e.json(&["history", "list"]);
        assert!(h.to_string().contains("transl"), "{h}");

        let (_, v) = e.json(&["translate", "--model", "gen", "--to", "en", "Я читаю."]);
        assert_eq!(v["text"], "From the general model.");
        assert_eq!(v["model_reason"], "explicit");
    }

    #[test]
    fn removed_translation_model_falls_back_with_a_note() {
        let e = two_model_env();
        let file = e.t.paths.models_dir().join("transl.gguf");
        std::fs::remove_file(file).unwrap();
        let (code, out, err) = e.run(&["translate", "--to", "en", "Я читаю."]);
        assert_eq!(code, 0, "{err}");
        assert_eq!(out, "From the general model.\n");
        assert!(
            err.contains("note: translation model 'transl' is broken; using 'gen'"),
            "{err}"
        );
    }

    #[test]
    fn only_a_translation_model_installed() {
        let e = Env::with_dicts();
        e.translation_model("transl");
        e.set_script(&Script {
            fallback: Some(ScriptedTurn::text(&[" I read."])),
            ..Script::default()
        });
        let (code, out, err) = e.run(&["translate", "--to", "en", "Я читаю."]);
        assert_eq!(code, 0, "{err}");
        assert_eq!(out, "I read.\n");

        let (code, out, err) = e.run(&["explain", "книгами"]);
        assert_eq!(code, 6, "{err}");
        assert!(out.contains("book"), "dictionary entries first: {out}");
        assert!(
            err.contains("AI explanation needs a general language model (translation-only models cannot explain words)"),
            "{err}"
        );
        let (code, out, err) = e.run(&["explain", "книгами", "--model", "transl"]);
        assert_eq!(code, 6, "{err}");
        assert!(out.contains("book"), "{out}");
    }

    #[test]
    fn explanation_names_the_general_model() {
        let e = two_model_env();
        e.set_script(&Script::turns(vec![ScriptedTurn::text(&[
            r#"{"lemma": "книга", "pos": "noun", "pronunciation": "", "meaning_in_context": "",
               "senses": ["book"], "examples": [], "notes": ""}"#,
        ])]));
        let (code, out, err) = e.run(&["explain", "книгами"]);
        assert_eq!(code, 0, "{err}");
        assert!(out.contains("AI explanation (gen)"), "{out}");
    }

    #[test]
    fn translation_model_session_unloads_when_idle() {
        let e = Env::with_dicts();
        e.translation_model("transl");
        e.config("[translate]\nmodel = \"transl\"\n[model]\nidle_unload_secs = 1\n");
        e.set_script(&Script {
            fallback: Some(ScriptedTurn::text(&["ok"])),
            ..Script::default()
        });
        let mut child = e.spawn(&["translate", "-i", "--to", "en"]);
        write_stdin(&mut child, "Привет\n");
        read_until(&mut child, "ok\n");
        std::thread::sleep(Duration::from_millis(1600));
        write_stdin(&mut child, "Пока\n");
        read_until(&mut child, "ok\n");
        write_stdin(&mut child, ":quit\n");
        let (code, _, err) = finish(child);
        assert_eq!(code, 0, "{err}");
        assert_eq!(err.matches("Loading transl").count(), 2, "{err}");
        assert!(err.contains("Model unloaded after 1 s"), "{err}");
    }
}

// ------------------------------------------------------------------ 007 Story 4 (T048, T049)

mod story4_007 {
    use super::*;

    fn rules_env() -> Env {
        let e = Env::with_dicts();
        e.model("gen").model("qwen");
        e.run(&["model", "use", "qwen", "--lang", "zh"]);
        e.set_script(&Script {
            fallback: Some(ScriptedTurn::text(&["ok"])),
            ..Script::default()
        });
        e
    }

    /// SC-008: each request names the model its language calls for.
    #[test]
    fn ten_mixed_requests_name_the_expected_model() {
        let e = rules_env();
        let translations: [(&str, &str, &str, &str); 7] = [
            ("我在读书。", "en", "qwen", "lang:zh"),
            ("I read.", "zh", "qwen", "lang:zh"),
            ("Я читаю.", "zh", "qwen", "lang:zh"),
            ("Я читаю.", "en", "gen", "active"),
            ("I read.", "ru", "gen", "active"),
            ("我在读书。", "ru", "qwen", "lang:zh"),
            ("Hello there.", "ru", "gen", "active"),
        ];
        for (text, to, id, reason) in translations {
            let (code, _, err) = e.run(&["translate", "--to", to, text]);
            assert_eq!(code, 0, "{err}");
            let suffix = if reason == "lang:zh" { " (zh)" } else { "" };
            assert!(
                err.contains(&format!(" · {id}{suffix}\n")),
                "{text} → {to}: {err}"
            );
            let (_, v) = e.json(&["translate", "--to", to, text]);
            assert_eq!(
                (v["model"].as_str(), v["model_reason"].as_str()),
                (Some(id), Some(reason))
            );
        }
        for (word, id) in [
            ("图书馆", "qwen (zh)"),
            ("книгами", "gen"),
            ("library", "gen"),
        ] {
            let (_, out, err) = e.run(&["explain", word]);
            assert!(
                out.contains(&format!("AI explanation ({id})")),
                "{word}: {out}{err}"
            );
        }
        let (_, v) = e.json(&["explain", "图书馆"]);
        assert_eq!(v["model"], "qwen");
        assert_eq!(v["model_reason"], "lang:zh");
    }

    #[test]
    fn interactive_session_switches_models_only_when_needed() {
        let e = rules_env();
        let (code, out, err) = e.run_with_stdin(
            &["translate", "-i", "--to", "en"],
            "Я читаю.\nЯ пишу.\n我在读书。\n我在写字。\n:to zh\nЯ читаю.\n:to en\nЯ читаю.\n:unload\nЯ пишу.\n",
        );
        assert_eq!(code, 0, "{err}");
        assert_eq!(out.lines().count(), 7, "{out}");
        // gen → qwen (zh source) → qwen (zh target, no switch) → gen → (unload) → gen
        assert_eq!(err.matches("loading qwen (lang:zh)…").count(), 1, "{err}");
        assert_eq!(err.matches("loading gen (active)…").count(), 1, "{err}");
        assert_eq!(err.matches("Loading qwen").count(), 1, "{err}");
        assert_eq!(err.matches("Loading gen").count(), 3, "{err}");
        assert!(err.contains("Model unloaded."), "{err}");
        assert!(err.contains("zh → en · qwen (zh)"), "{err}");
        assert!(err.contains("ru → zh · qwen (zh)"), "{err}");
    }
}
