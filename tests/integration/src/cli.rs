//! The `memforge` program, built here so that Cargo tells the tests where it is.

use std::process::ExitCode;

fn main() -> ExitCode {
    memforge_cli::main()
}
