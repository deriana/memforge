//! The commands. Each one prints its result through [`Output`].

mod memory;
mod process;
mod scan;
mod snapshot;

use memforge_core::{MemoryRegion, Platform, Result, Support};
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
        Command::Snapshot(command) => snapshot::run(command, platform, output),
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

fn region_row(region: &MemoryRegion) -> [String; 7] {
    let guard = if region.guarded { " guard" } else { "" };
    [
        region.range.start().to_string(),
        region.range.end().to_string(),
        memforge_app::format_size(region.range.size()),
        format!("{}{guard}", region.permissions),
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
    let headers = ["START", "END", "SIZE", "PERM", "TYPE", "SHARING", "NAME"];
    output.table(headers, regions.iter().map(region_row))
}
