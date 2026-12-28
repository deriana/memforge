//! The commands. Each one prints its result through [`Output`].

mod freeze;
mod memory;
mod pointer;
mod process;
mod protect;
mod scan;
mod snapshot;
mod watch;

use std::io::{IsTerminal, Write};

use memforge_core::{Error, MemoryRegion, Platform, Result, Support};
use memforge_platform::native;
use serde_json::{Value, json};

use crate::args::Command;
use crate::json;
use crate::output::Output;

pub fn run(command: Command, output: &mut Output) -> Result<()> {
    if let Command::Tui { folder } = command {
        return memforge_tui::run(native().into(), folder);
    }
    let platform = native();
    let platform = platform.as_ref();
    match command {
        Command::Capabilities => capabilities(platform, output),
        Command::Process(command) => process::run(command, platform, output),
        Command::Memory(command) => memory::run(command, platform, output),
        Command::Scan(arguments) => scan::run(arguments, platform, output),
        Command::Pointer(command) => pointer::run(command, platform, output),
        Command::Snapshot(command) => snapshot::run(command, platform, output),
        Command::Mcp { allow, write } => {
            let options = memforge_mcp::Options {
                allowed: allow,
                write,
            };
            memforge_mcp::serve(
                platform,
                &options,
                std::io::BufReader::new(std::io::stdin()),
                &mut std::io::stdout(),
                &mut std::io::stderr(),
            )
        }
        Command::Tui { .. } => Ok(()), // handled above
    }
}

fn capabilities(platform: &dyn Platform, output: &mut Output) -> Result<()> {
    let capabilities = platform.capabilities();
    if output.is_json() {
        let entries: Vec<Value> = capabilities
            .iter()
            .map(|(capability, support)| {
                let mut entry = json::support(support);
                entry["capability"] = capability.to_string().into();
                entry
            })
            .collect();
        let data = json!({ "platform": capabilities.platform(), "capabilities": entries });
        return output.document("capabilities", data);
    }
    output.field("Platform", capabilities.platform())?;
    output.line("")?;
    let rows = capabilities.iter().map(|(capability, support)| {
        let (status, detail) = match support {
            Support::Available { backend } => ("available", backend.clone()),
            Support::Restricted { backend, condition } => {
                ("restricted", format!("{backend}: {condition}"))
            }
            Support::Unsupported { reason } => ("unsupported", reason.clone()),
        };
        [capability.to_string(), status.into(), detail]
    });
    output.table(["CAPABILITY", "STATUS", "DETAIL"], rows)
}

fn optional(value: Option<impl ToString>) -> String {
    value.map_or_else(|| "-".into(), |value| value.to_string())
}

fn region_row(region: &MemoryRegion) -> [String; 8] {
    [
        region.range.start().to_string(),
        region.range.end().to_string(),
        memforge_app::format_size(region.range.size()),
        memforge_app::format_protection(region),
        optional(region.initial_permissions),
        format!("{} {}", region.state, region.memory_type),
        optional(
            region
                .shared
                .map(|shared| if shared { "shared" } else { "private" }),
        ),
        region.name().unwrap_or("-").into(),
    ]
}

fn region_table(regions: &[MemoryRegion], output: &mut Output) -> Result<()> {
    let headers = [
        "START", "END", "SIZE", "PERM", "INITIAL", "TYPE", "SHARING", "NAME",
    ];
    output.table(headers, regions.iter().map(region_row))
}

/// Asks the user, who has to be at a terminal.
fn confirm(question: &str) -> Result<()> {
    if !std::io::stdin().is_terminal() {
        return Err(Error::InvalidInput(
            "this has to be confirmed; add --yes to do so in a script".into(),
        ));
    }
    eprint!("{}\nContinue? [y/N] ", printable_lines(question));
    let _ = std::io::stderr().flush();
    let mut answer = String::new();
    std::io::stdin()
        .read_line(&mut answer)
        .map_err(|error| Error::os("read the answer", error))?;
    if matches!(answer.trim().to_lowercase().as_str(), "y" | "yes") {
        Ok(())
    } else {
        Err(Error::Cancelled)
    }
}

/// The question may contain names chosen by others.
fn printable_lines(text: &str) -> String {
    let lines: Vec<String> = text.lines().map(memforge_app::printable).collect();
    lines.join("\n")
}
