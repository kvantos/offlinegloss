//! `dictbuild` — reproducible builder for the curated dictionary catalog.
//! See tools/dictbuild/README.md for the release procedure.

mod bench;
mod cedict;
mod fetch;
mod publish;
mod sources;
mod verify;
mod wiktextract;

use std::path::PathBuf;

use anyhow::bail;
use clap::{Parser, Subcommand};

use sources::SourcesFile;

#[derive(Parser)]
#[command(
    name = "dictbuild",
    about = "Build the OfflineGloss dictionary catalog"
)]
struct Cli {
    /// Pinned sources and catalog outputs
    #[arg(long, global = true, default_value = "tools/dictbuild/sources.toml")]
    sources: PathBuf,
    /// Download cache for upstream sources
    #[arg(long, global = true, default_value = "target/dictbuild/cache")]
    cache: PathBuf,
    /// Directory for built .ogdict files
    #[arg(long, global = true, default_value = "target/dictbuild/out")]
    out: PathBuf,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Download current upstream sources and record their sha256 and date
    Pin {
        /// Source keys to pin (default: all)
        keys: Vec<String>,
    },
    /// Build .ogdict files from the pinned sources
    Build {
        /// Only these dictionary ids (default: all)
        #[arg(long = "only", value_name = "ID")]
        only: Vec<String>,
        /// Build each dictionary twice and fail if the files differ (FR-017)
        #[arg(long)]
        check_reproducible: bool,
    },
    /// Compress built dictionaries and write catalog.json
    Publish {
        /// Base URL the files will be served from (release download URL)
        #[arg(long)]
        base_url: String,
        /// Output directory for .ogdict.zst files and catalog.json
        #[arg(long, default_value = "target/dictbuild/dist")]
        dist: PathBuf,
    },
    /// Check lookup quality against tools/dictbuild/data/*.tsv (SC-002, SC-003)
    Verify,
    /// Measure lookup latency (SC-001)
    Bench,
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    match cli.cmd {
        Cmd::Pin { keys } => {
            let mut s = SourcesFile::load(&cli.sources)?;
            let keys: Vec<String> = if keys.is_empty() {
                s.sources.keys().cloned().collect()
            } else {
                keys
            };
            for k in &keys {
                let Some(src) = s.sources.get_mut(k) else {
                    bail!("unknown source '{k}'")
                };
                fetch::pin(k, src, &cli.cache)?;
                // Save after each source so a later failure keeps earlier pins.
                s.save(&cli.sources)?;
            }
            Ok(())
        }
        Cmd::Build {
            only,
            check_reproducible,
        } => {
            let s = SourcesFile::load(&cli.sources)?;
            publish::build(&s, &cli.cache, &cli.out, &only, check_reproducible)
        }
        Cmd::Publish { base_url, dist } => {
            let s = SourcesFile::load(&cli.sources)?;
            let now = time::OffsetDateTime::now_utc()
                .replace_nanosecond(0)?
                .format(&time::format_description::well_known::Rfc3339)?;
            let c = publish::publish(&s, &cli.out, &dist, &base_url, &now)?;
            eprintln!(
                "Wrote {} ({} dictionaries)",
                dist.join("catalog.json").display(),
                c.dictionaries.len()
            );
            Ok(())
        }
        Cmd::Verify | Cmd::Bench => {
            bail!(
                "not implemented yet (feature 001 Polish phase, see specs/001-dictionary-lookup/tasks.md)"
            )
        }
    }
}
