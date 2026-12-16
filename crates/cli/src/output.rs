//! Human vs JSON output, colors, error documents and exit codes
//! (specs/001-dictionary-lookup/contracts/cli.md).

pub mod findings;

use std::io::IsTerminal;

use offlinegloss_core::CoreError;
use offlinegloss_core::llm::LlmError;
use offlinegloss_core::settings::ColorMode;
use offlinegloss_remote::RemoteError;
use owo_colors::OwoColorize;
use serde::Serialize;

/// Exit codes from the CLI contract.
pub mod exit {
    pub const OK: u8 = 0;
    pub const NOT_FOUND: u8 = 1;
    pub const USAGE: u8 = 2;
    pub const NETWORK: u8 = 3;
    pub const DATA: u8 = 4;
    pub const CONFLICT: u8 = 5;
    pub const MODEL_NEEDED: u8 = 6;
    pub const MEMORY: u8 = 7;
    pub const CANCELLED: u8 = 130;
}

#[derive(Debug)]
pub enum CliError {
    Core(CoreError),
    Remote(RemoteError),
    Llm(LlmError),
    Usage(String),
    /// Bad or missing data files, with a message of its own (exit 4).
    Data(String),
    /// A server or site could not be reached, with a message of its own (exit 3).
    Network(String),
}

impl From<LlmError> for CliError {
    fn from(e: LlmError) -> Self {
        match e {
            LlmError::Core(c) => CliError::Core(c),
            other => CliError::Llm(other),
        }
    }
}

impl From<RemoteError> for CliError {
    fn from(e: RemoteError) -> Self {
        match e {
            RemoteError::Core(c) => CliError::Core(c),
            other => CliError::Remote(other),
        }
    }
}

impl From<CoreError> for CliError {
    fn from(e: CoreError) -> Self {
        CliError::Core(e)
    }
}

impl CliError {
    pub fn code(&self) -> &'static str {
        match self {
            CliError::Core(e) => e.code(),
            CliError::Remote(e) => e.code(),
            CliError::Llm(e) => e.code(),
            CliError::Usage(_) => "usage",
            CliError::Data(_) => "data",
            CliError::Network(_) => "network",
        }
    }

    pub fn exit_code(&self) -> u8 {
        match self.code() {
            "not_found" => exit::NOT_FOUND,
            "usage" => exit::USAGE,
            "network" => exit::NETWORK,
            "conflict" => exit::CONFLICT,
            "model_needed" | "engine_unavailable" | "busy" => exit::MODEL_NEEDED,
            "unauthorized" | "forbidden" | "invalid_input" | "payload_too_large" => exit::USAGE,
            "memory" => exit::MEMORY,
            "cancelled" => exit::CANCELLED,
            _ => exit::DATA,
        }
    }

    pub fn message(&self) -> String {
        match self {
            CliError::Core(e) => e.to_string(),
            CliError::Remote(e) => e.to_string(),
            CliError::Llm(e) => e.to_string(),
            CliError::Usage(m) | CliError::Data(m) | CliError::Network(m) => m.clone(),
        }
    }
}

pub type CliResult<T = u8> = Result<T, CliError>;

#[derive(Debug, Clone, Copy)]
pub struct Output {
    pub json: bool,
    pub color: bool,
}

impl Output {
    /// Color: explicit flag > config > auto (stdout is a terminal and `NO_COLOR` unset).
    /// JSON output is never colored.
    pub fn new(json: bool, flag: Option<ColorMode>, configured: ColorMode) -> Self {
        let mode = flag.unwrap_or(configured);
        let color = !json
            && match mode {
                ColorMode::Always => true,
                ColorMode::Never => false,
                ColorMode::Auto => {
                    std::env::var_os("NO_COLOR").is_none_or(|v| v.is_empty())
                        && std::io::stdout().is_terminal()
                }
            };
        Self { json, color }
    }

    pub fn print_json<T: Serialize>(&self, value: &T) {
        crate::outln!(
            "{}",
            serde_json::to_string_pretty(value).expect("output types are serializable")
        );
    }

    /// Prints an error: JSON document on stdout with `--json`, otherwise to stderr.
    pub fn error(&self, e: &CliError) {
        if self.json {
            self.print_json(&serde_json::json!({
                "error": { "code": e.code(), "message": e.message() }
            }));
        } else if self.color {
            crate::errln!("{} {}", "error:".red().bold(), e.message());
        } else {
            crate::errln!("error: {}", e.message());
        }
    }

    pub fn bold(&self, s: &str) -> String {
        if self.color {
            s.bold().to_string()
        } else {
            s.to_owned()
        }
    }

    pub fn dim(&self, s: &str) -> String {
        if self.color {
            s.dimmed().to_string()
        } else {
            s.to_owned()
        }
    }

    pub fn accent(&self, s: &str) -> String {
        if self.color {
            s.cyan().to_string()
        } else {
            s.to_owned()
        }
    }
}

/// Writes to stdout. When the reader has gone away (`offlinegloss … | head`),
/// exits quietly instead of panicking like `println!` does.
pub fn write_stdout(args: std::fmt::Arguments<'_>) {
    use std::io::Write;
    let mut out = std::io::stdout().lock();
    if let Err(e) = out.write_fmt(args).and_then(|()| out.flush()) {
        if e.kind() == std::io::ErrorKind::BrokenPipe {
            std::process::exit(0);
        }
        write_stderr(format_args!("error: cannot write to stdout: {e}\n"));
        std::process::exit(1);
    }
}

/// Writes to stderr. When the reader has gone away (`offlinegloss … 2>&1 | head`), the
/// message is lost but the command goes on and ends with its own exit code, instead of
/// panicking like `eprintln!` does.
pub fn write_stderr(args: std::fmt::Arguments<'_>) {
    use std::io::Write;
    let mut err = std::io::stderr().lock();
    let _ = err.write_fmt(args).and_then(|()| err.flush());
}

/// `eprintln!` that tolerates a closed stderr; see [`write_stderr`].
#[macro_export]
macro_rules! errln {
    () => { $crate::output::write_stderr(format_args!("\n")) };
    ($($arg:tt)*) => { $crate::output::write_stderr(format_args!("{}\n", format_args!($($arg)*))) };
}

/// `eprint!` that tolerates a closed stderr; see [`write_stderr`].
#[macro_export]
macro_rules! err {
    ($($arg:tt)*) => { $crate::output::write_stderr(format_args!($($arg)*)) };
}

/// `println!` that tolerates a closed stdout; see [`write_stdout`].
#[macro_export]
macro_rules! outln {
    () => { $crate::output::write_stdout(format_args!("\n")) };
    ($($arg:tt)*) => { $crate::output::write_stdout(format_args!("{}\n", format_args!($($arg)*))) };
}

/// `print!` that tolerates a closed stdout; see [`write_stdout`].
#[macro_export]
macro_rules! out {
    ($($arg:tt)*) => { $crate::output::write_stdout(format_args!($($arg)*)) };
}
