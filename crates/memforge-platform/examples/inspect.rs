//! Shows what the native backend sees, until there is a real interface.
//!
//! ```text
//! cargo run -p memforge-platform --example inspect           # capabilities and processes
//! cargo run -p memforge-platform --example inspect -- <PID>  # regions of one process
//! ```

use std::process::ExitCode;

use memforge_core::{ProcessId, ProcessInfo, Result};

fn main() -> ExitCode {
    let result = match std::env::args().nth(1).map(|pid| pid.parse()) {
        None => overview(),
        Some(Ok(pid)) => regions(ProcessId::new(pid)),
        Some(Err(_)) => {
            eprintln!("usage: inspect [PID]");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn overview() -> Result<()> {
    let platform = memforge_platform::native();
    let capabilities = platform.capabilities();
    println!("{}", capabilities.platform());
    for (capability, support) in capabilities.iter() {
        println!("  {capability}: {support:?}");
    }
    for process in platform.processes()? {
        print_process(&process);
    }
    Ok(())
}

fn regions(pid: ProcessId) -> Result<()> {
    let memory = memforge_platform::native().attach(pid)?;
    print_process(memory.process());
    for region in memory.regions()? {
        println!(
            "{} {:>12} {} {:<9} {:<9} {}",
            region.range,
            region.range.size(),
            region.permissions,
            region.state,
            region.memory_type,
            clean(region.name().unwrap_or("")),
        );
    }
    Ok(())
}

fn print_process(process: &ProcessInfo) {
    println!(
        "{:>7} {:<7} {:<24} {} [{}]",
        process.pid,
        process
            .architecture
            .map_or("-".into(), |architecture| architecture.to_string()),
        clean(process.owner.as_deref().unwrap_or("-")),
        clean(&process.name),
        clean(process.path.as_deref().unwrap_or("-")),
    );
}

/// Names come from other processes and must not control the terminal.
fn clean(text: &str) -> String {
    text.replace(char::is_control, "\u{fffd}")
}
