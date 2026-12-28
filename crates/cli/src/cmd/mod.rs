//! Subcommand implementations.

pub mod config;
#[cfg(feature = "dev-fixtures")]
pub mod dev;
pub mod dict;
pub mod eval;
pub mod explain;
pub mod fav;
pub mod history;
pub mod lookup;
pub mod mcp;
pub mod model;
pub mod phrase;
mod phrase_ai;
pub mod serve;
pub mod server;
pub mod text;
pub mod translate;
pub mod write;

use std::io::{BufRead, Write};

use offlinegloss_core::paths::Paths;
use offlinegloss_core::settings::Settings;
use offlinegloss_core::userdata::db::UserDb;

use crate::output::{CliResult, Output};

/// Everything a command needs.
pub struct Ctx {
    pub out: Output,
    pub paths: Paths,
    pub settings: Settings,
    pub no_history: bool,
}

impl Ctx {
    pub fn db(&self) -> CliResult<UserDb> {
        Ok(UserDb::open(&self.paths.user_db())?)
    }
}

/// A result as JSON with `"server"` added: the `host:port` that made it, null for local
/// results (specs/003-home-server contracts/cli.md).
pub fn with_server(result: &impl serde::Serialize, server: Option<&str>) -> serde_json::Value {
    let mut v = serde_json::to_value(result).expect("results serialize");
    if let serde_json::Value::Object(m) = &mut v {
        m.insert("server".into(), server.into());
    }
    v
}

/// Asks a yes/no question on stderr; `false` unless the answer is yes.
pub fn confirm(question: &str) -> bool {
    crate::err!("{question} [y/N] ");
    let _ = std::io::stderr().flush();
    let mut answer = String::new();
    let _ = std::io::stdin().lock().read_line(&mut answer);
    matches!(answer.trim(), "y" | "Y" | "yes" | "Yes")
}

/// Terminal columns taken by `s` (CJK characters take two).
pub fn display_width(s: &str) -> usize {
    unicode_width::UnicodeWidthStr::width(s)
}

pub fn print_table<const N: usize>(ctx: &Ctx, header: [&str; N], rows: &[[String; N]]) {
    let mut widths = header.map(display_width);
    for r in rows {
        for (w, c) in widths.iter_mut().zip(r) {
            *w = (*w).max(display_width(c));
        }
    }
    let line = |cells: Vec<String>| {
        let mut s = String::new();
        for (i, c) in cells.iter().enumerate() {
            if i + 1 == N {
                s.push_str(c);
            } else {
                let pad = widths[i] - display_width(c);
                s.push_str(c);
                s.push_str(&" ".repeat(pad + 2));
            }
        }
        s
    };
    crate::outln!(
        "{}",
        ctx.out
            .dim(&line(header.iter().map(|h| h.to_string()).collect()))
    );
    for r in rows {
        crate::outln!("{}", line(r.to_vec()));
    }
}

#[cfg(test)]
mod tests {
    use super::display_width;

    #[test]
    fn wide_characters_count_twice() {
        assert_eq!(display_width("abc"), 3);
        assert_eq!(display_width("книга"), 5);
        assert_eq!(display_width("汉语词典（维基词典）"), 20);
    }
}
