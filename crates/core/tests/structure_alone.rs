//! 011 T008: `structure` uses neither the writing check nor a model, and only the files of
//! the languages name a language (FR-022, FR-024).

use std::fs;
use std::path::{Path, PathBuf};

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            files(&p, out);
        } else if p.extension().is_some_and(|e| e == "rs") {
            out.push(p);
        }
    }
}

#[test]
fn structure_stands_alone() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/structure");
    let mut all = Vec::new();
    files(&root, &mut all);
    assert!(all.len() >= 10);
    for p in all {
        let s = fs::read_to_string(&p).unwrap();
        for other in ["crate::write", "crate::llm", "super::write", "super::llm"] {
            assert!(!s.contains(other), "{} uses {other}", p.display());
        }
        let language = p.parent().unwrap().ends_with("lang") && !p.ends_with("mod.rs");
        if language {
            continue;
        }
        for name in [
            "English", "Russian", "Chinese", "\"en\"", "\"ru\"", "\"zh\"", "Lang::",
        ] {
            assert!(!s.contains(name), "{} names {name}", p.display());
        }
    }
}
