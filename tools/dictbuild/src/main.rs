//! `dictbuild` — reproducible builder for the curated dictionary catalog.
//! Subcommands are implemented in feature 001 US2 (build/publish) and Polish (verify/bench).

mod bench;
mod cedict;
mod publish;
mod verify;
mod wiktextract;

use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(
    name = "dictbuild",
    about = "Build the OfflineGloss dictionary catalog"
)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Build .ogdict files from pinned upstream sources (sources.toml)
    Build,
    /// Compress, checksum and write catalog.json
    Publish,
    /// Check lookup quality against tools/dictbuild/data/*.tsv (SC-002, SC-003)
    Verify,
    /// Measure lookup latency (SC-001)
    Bench,
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let name = match cli.cmd {
        Cmd::Build => "build",
        Cmd::Publish => "publish",
        Cmd::Verify => "verify",
        Cmd::Bench => "bench",
    };
    anyhow::bail!(
        "`dictbuild {name}` is not implemented yet (see specs/001-dictionary-lookup/tasks.md)"
    )
}
