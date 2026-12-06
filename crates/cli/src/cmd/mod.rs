//! Subcommand implementations.

pub mod config;
#[cfg(feature = "dev-fixtures")]
pub mod dev;
pub mod dict;
pub mod fav;
pub mod history;
pub mod lookup;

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

/// Asks a yes/no question on stderr; `false` unless the answer is yes.
pub fn confirm(question: &str) -> bool {
    eprint!("{question} [y/N] ");
    let _ = std::io::stderr().flush();
    let mut answer = String::new();
    let _ = std::io::stdin().lock().read_line(&mut answer);
    matches!(answer.trim(), "y" | "Y" | "yes" | "Yes")
}

pub fn print_table<const N: usize>(ctx: &Ctx, header: [&str; N], rows: &[[String; N]]) {
    let mut widths = header.map(|h| h.chars().count());
    for r in rows {
        for (w, c) in widths.iter_mut().zip(r) {
            *w = (*w).max(c.chars().count());
        }
    }
    let line = |cells: Vec<String>| {
        let mut s = String::new();
        for (i, c) in cells.iter().enumerate() {
            if i + 1 == N {
                s.push_str(c);
            } else {
                let pad = widths[i] - c.chars().count();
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
