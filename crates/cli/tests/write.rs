//! 008: `write check` (contracts/cli.md), without a model, server or network.

mod common;

use common::Env;
use serde_json::Value;

const MAIL: &str = "Subject: Budget figures\n\nHi Anna,\n\nWe will utilize the new tool in order to make reports. The instructions weren't\nfollowed.\n";

fn file(env: &Env, name: &str, content: impl AsRef<[u8]>) -> String {
    let p = env.t.dir.path().join(name);
    std::fs::write(&p, content).unwrap();
    p.to_str().unwrap().to_owned()
}

#[test]
fn check_human_output() {
    let env = Env::new();
    let (code, out, err) = env.run(&["write", "check", "--file", &file(&env, "m.txt", MAIL)]);
    assert_eq!(code, 0, "{err}");
    insta::assert_snapshot!(out);
    assert!(
        err.contains("spelling not checked") && err.contains("wikt-en-en"),
        "{err}"
    );
    assert!(!out.contains('\x1b'));
}

#[test]
fn colors_keep_the_brackets_and_numbers() {
    let env = Env::new();
    let args = ["--color", "always", "write", "check", "We utilize it."];
    // `Env` sets `--color never` first; the last one wins only for single values.
    let o = std::process::Command::new(env!("CARGO_BIN_EXE_offlinegloss"))
        .arg("--data-dir")
        .arg(env.t.paths.data_dir())
        .args(args)
        .env("OFFLINEGLOSS_CONFIG", &env.config)
        .output()
        .unwrap();
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(out.contains("\x1b["), "{out}");
    assert!(out.contains('[') && out.contains('¹'));
}

#[test]
fn text_from_argument_file_and_stdin_give_the_same_result() {
    let env = Env::new();
    let path = file(&env, "m.txt", MAIL);
    let a = env.run(&["write", "check", MAIL]);
    let b = env.run(&["write", "check", "--file", &path]);
    let c = env.run_with_stdin(&["write", "check"], MAIL);
    let d = env.run_with_stdin(&["write", "check"], &format!("\u{feff}{MAIL}"));
    assert_eq!(a.0, 0);
    assert_eq!(a, b);
    assert_eq!(a, c);
    assert_eq!(a, d);
    assert_eq!(a, env.run(&["write", "check", MAIL]));
}

#[test]
fn wrong_input_is_a_usage_error() {
    let env = Env::new();
    let path = file(&env, "m.txt", MAIL);
    let latin1 = file(&env, "l.txt", b"caf\xe9 is open today");
    for (args, why) in [
        (vec!["Text.", "--file", &path], "cannot be used"),
        (vec!["--file", "/does/not/exist"], "cannot read"),
        (vec!["--file", &latin1], "not UTF-8"),
        (vec!["   "], "empty"),
        (vec![], "empty"),
        (vec!["Я читаю книгу."], "only English"),
        (vec!["Text.", "--profile", "letter"], "email or document"),
    ] {
        let mut a = vec!["write", "check"];
        a.extend(&args);
        let (code, out, err) = env.run(&a);
        assert_eq!(code, 2, "{args:?}: {err}");
        assert!(err.contains(why), "{args:?}: {err}");
        assert!(out.is_empty());
    }
    let long = file(&env, "long.txt", "We left. ".repeat(12_000));
    let (code, _, err) = env.run(&["write", "check", "--file", &long]);
    assert_eq!(code, 2);
    assert!(err.contains("100000"), "{err}");
}

#[cfg(target_os = "linux")]
#[test]
fn no_text_on_a_terminal_is_a_usage_error() {
    let env = Env::new();
    let (code, out) = env.run_tty(&["write", "check"], "");
    assert_eq!(code, 2, "{out}");
    assert!(out.contains("--file"), "{out}");
}

#[test]
fn json_has_every_field_of_the_contract() {
    let env = Env::new();
    let (code, v) = env.json(&["write", "check", MAIL]);
    assert_eq!(code, 0);
    assert_eq!(v["profile"], "email");
    for k in ["intent", "main_message", "tone", "model"] {
        assert_eq!(v[k], Value::Null, "{k}");
    }
    assert_eq!(v["audience"], "general");
    assert_eq!(v["summary"]["by_category"]["simpler_word"], 2);
    assert_eq!(v["summary"]["skipped"][0]["check"], "spelling");
    let f = &v["findings"][0];
    assert_eq!(f["id"], "r1");
    assert_eq!(f["origin"], "rule");
    assert_eq!(f["priority"], "normal");
    assert_eq!(f["places"][0]["quote"], "utilize");
    assert_eq!(f["suggestions"][0], "use");
    assert!(f["reason"].as_str().unwrap().len() > 10);

    let (code, v) = env.json(&["write", "check", " "]);
    assert_eq!((code, &v["error"]["code"]), (2, &Value::from("usage")));
}

#[test]
fn nothing_found() {
    let env = Env::new();
    let (code, out, _) = env.run(&["write", "check", "We went home."]);
    assert_eq!(code, 0);
    assert!(out.contains("Nothing found."), "{out}");
    assert!(out.contains("0 findings · 1 sentence · 3 words"), "{out}");
}

#[test]
fn profile_and_settings() {
    let env = Env::new();
    let t = format!("Now {}.", ["we"; 23].join(" "));
    let (_, v) = env.json(&["write", "check", &t]);
    assert_eq!(v["profile"], "document");
    assert!(v["summary"]["by_category"].get("long_sentence").is_none());
    let (_, v) = env.json(&["write", "check", &t, "--profile", "email"]);
    assert_eq!(v["summary"]["by_category"]["long_sentence"], 1);

    env.config("[write]\noff = [\"filler\"]\n[write.document]\nsentence_words = 23\n");
    let (_, out, _) = env.run(&["write", "check", &format!("He quickly left. {t}")]);
    assert!(
        out.contains("1 finding ·") && out.contains("off: filler"),
        "{out}"
    );

    env.config("[write.email]\ngrade = 99\n");
    let (code, _, err) = env.run(&["write", "check", &t]);
    assert_eq!(code, 2);
    assert!(err.contains("write.email.grade"), "{err}");
}

#[test]
fn terminal_control_characters_are_not_printed() {
    let env = Env::new();
    let (_, out, _) = env.run(&["write", "check", "We \x1b[31mutilize\x07 it.\r\nBye."]);
    assert!(!out.contains(['\x1b', '\x07', '\r']), "{out:?}");
}

/// 008 T015: no checked text is stored (FR-031, SC-007).
#[test]
fn nothing_is_stored() {
    let env = Env::with_dicts();
    let mark = "xylophonequartz";
    let t = format!("We utilize the {mark} very often. Subject {mark}.");
    for args in [
        vec!["write", "check", &t],
        vec!["--json", "write", "check", &t],
    ] {
        assert_eq!(env.run(&args).0, 0);
    }
    assert_eq!(env.run_with_stdin(&["write", "check"], &t).0, 0);

    fn files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                files(&p, out)
            } else {
                out.push(p)
            }
        }
    }
    let mut all = Vec::new();
    files(env.t.dir.path(), &mut all);
    assert!(all.len() > 2);
    for p in all {
        let data = std::fs::read(&p).unwrap();
        let found = data.windows(mark.len()).any(|w| w == mark.as_bytes());
        assert!(!found, "{} has the text", p.display());
    }
    let (_, v) = env.json(&["history", "list"]);
    assert!(!v.to_string().contains(mark));
}
