//! `offlinegloss` — offline dictionary and translator for Chinese, English and Russian.

mod cmd;
mod engine;
mod output;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand, ValueEnum};
use offlinegloss_core::paths::{self, Paths};
use offlinegloss_core::settings::{ColorMode, Settings};

use cmd::Ctx;
use output::{CliResult, Output};

#[derive(Debug, Parser)]
#[command(
    name = "offlinegloss",
    version,
    about = "Offline dictionary and translator for Chinese, English and Russian"
)]
struct Cli {
    /// Data directory (default: platform data dir; env OFFLINEGLOSS_DATA_DIR)
    #[arg(long, global = true, value_name = "PATH")]
    data_dir: Option<PathBuf>,
    /// Machine-readable JSON output on stdout
    #[arg(long, global = true)]
    json: bool,
    /// Do not record this invocation in the lookup history
    #[arg(long, global = true)]
    no_history: bool,
    /// Colorize human-readable output
    #[arg(long, global = true, value_enum, value_name = "WHEN")]
    color: Option<ColorArg>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum ColorArg {
    Auto,
    Always,
    Never,
}

impl From<ColorArg> for ColorMode {
    fn from(c: ColorArg) -> Self {
        match c {
            ColorArg::Auto => ColorMode::Auto,
            ColorArg::Always => ColorMode::Always,
            ColorArg::Never => ColorMode::Never,
        }
    }
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Look up a word in all enabled dictionaries
    Lookup(cmd::lookup::LookupArgs),
    /// List headwords starting with a prefix
    Suggest(cmd::lookup::SuggestArgs),
    /// Install and manage dictionaries
    Dict(cmd::dict::DictArgs),
    /// Show or clear the lookup history
    History(cmd::history::HistoryArgs),
    /// Manage favorites
    Fav(cmd::fav::FavArgs),
    /// Read or change settings
    Config(cmd::config::ConfigArgs),
    /// Translate text with the language model (local or on the home server)
    Translate(cmd::translate::TranslateArgs),
    /// Explain a word with the dictionary and the language model (local or on the home server)
    Explain(cmd::explain::ExplainArgs),
    /// Show the paragraphs of a text (English, Russian or Chinese), without a model
    Text(cmd::text::TextArgs),
    /// Check your own English text: what could be better, and why
    Write(cmd::write::WriteArgs),
    /// Find other ways to say a word or an idea: synonyms, phrases, idioms
    Phrase(cmd::phrase::PhraseArgs),
    /// Run the built-in evaluation set and write a report
    Eval(cmd::eval::EvalArgs),
    /// Install and manage language models
    Model(cmd::model::ModelArgs),
    /// Offer dictionaries, translation and explanations to other programs (HTTP API)
    Serve(cmd::serve::ServeArgs),
    /// Check a home server, or show this machine's server token
    Server(cmd::server::ServerArgs),
    /// Offer dictionaries, translation and explanations to AI hosts (MCP over stdio)
    Mcp(cmd::mcp::McpArgs),
    #[cfg(feature = "dev-fixtures")]
    #[command(hide = true)]
    Dev(cmd::dev::DevArgs),
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let mut out = Output::new(cli.json, cli.color.map(Into::into), ColorMode::Auto);
    match run(&cli, &mut out) {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            out.error(&e);
            ExitCode::from(e.exit_code())
        }
    }
}

fn run(cli: &Cli, out: &mut Output) -> CliResult {
    let settings = Settings::load(&paths::config_file()?)?;
    *out = Output::new(cli.json, cli.color.map(Into::into), settings.output.color);
    let paths = Paths::resolve(cli.data_dir.as_deref(), settings.data_dir.as_deref())?;
    paths.ensure()?;
    let ctx = Ctx {
        out: *out,
        paths,
        settings,
        no_history: cli.no_history,
    };
    match &cli.command {
        Command::Lookup(a) => cmd::lookup::run_lookup(&ctx, a),
        Command::Suggest(a) => cmd::lookup::run_suggest(&ctx, a),
        Command::Dict(a) => cmd::dict::run(&ctx, a),
        Command::History(a) => cmd::history::run(&ctx, a),
        Command::Fav(a) => cmd::fav::run(&ctx, a),
        Command::Config(a) => cmd::config::run(&ctx, a),
        Command::Translate(a) => cmd::translate::run(&ctx, a),
        Command::Explain(a) => cmd::explain::run(&ctx, a),
        Command::Text(a) => cmd::text::run(&ctx, a),
        Command::Write(a) => cmd::write::run(&ctx, a),
        Command::Phrase(a) => cmd::phrase::run(&ctx, a),
        Command::Eval(a) => cmd::eval::run(&ctx, a),
        Command::Model(a) => cmd::model::run(&ctx, a),
        Command::Serve(a) => cmd::serve::run(&ctx, a),
        Command::Server(a) => cmd::server::run(&ctx, a),
        Command::Mcp(a) => cmd::mcp::run(&ctx, a),
        #[cfg(feature = "dev-fixtures")]
        Command::Dev(a) => cmd::dev::run(&ctx, a),
    }
}
