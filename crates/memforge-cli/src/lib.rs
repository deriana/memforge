//! The command line interface of MemForge.
//!
//! It is a library so that the integration tests can build the program too.

#![forbid(unsafe_code)]

mod args;
mod commands;
mod interrupt;
mod json;
mod output;

use std::io::ErrorKind;
use std::process::ExitCode;

use clap::Parser;
use memforge_core::Error;
use tracing::Level;

use args::{Arguments, Command};
use output::Output;

/// Runs the program with the arguments it was started with.
pub fn main() -> ExitCode {
    let arguments = Arguments::parse();
    // Diagnostics would end up in the middle of the terminal interface.
    if !matches!(arguments.command, Command::Tui { .. }) {
        tracing_subscriber::fmt()
            .with_writer(std::io::stderr)
            .with_max_level(match arguments.verbose {
                0 => Level::WARN,
                1 => Level::INFO,
                2 => Level::DEBUG,
                _ => Level::TRACE,
            })
            .init();
    }
    let mut output = Output::new(arguments.json);
    let result = interrupt::install()
        .and_then(|()| commands::run(arguments.command, &mut output))
        .and_then(|()| output.finish());
    match result {
        Ok(()) => ExitCode::SUCCESS,
        // The reader of a pipe, such as `head`, has seen enough.
        Err(Error::Os { source, .. }) if source.kind() == ErrorKind::BrokenPipe => {
            ExitCode::SUCCESS
        }
        Err(error) => {
            output.error(&error);
            ExitCode::from(exit_code(&error))
        }
    }
}

/// Listed in `docs/cli.md`. Clap also uses 2 for wrong arguments.
fn exit_code(error: &Error) -> u8 {
    match error {
        Error::InvalidInput(_) | Error::LimitExceeded(_) => 2,
        Error::PermissionDenied { .. } => 3,
        Error::ProcessNotFound(_) | Error::ProcessExited(_) | Error::ProcessMismatch { .. } => 4,
        Error::InvalidFile(_) => 5,
        Error::Unsupported { .. } => 6,
        Error::Cancelled => 130,
        _ => 1,
    }
}
