use memforge_app::{hex_line, read_bytes};
use memforge_core::{AddressRange, Error, MemoryAddress, Platform, ProcessId, Result};
use serde_json::{Value, json};

use super::region_table;
use crate::args::MemoryCommand;
use crate::json;
use crate::output::Output;

const MAX_LENGTH: u64 = 1 << 20;
const BYTES_PER_LINE: usize = 16;

pub fn run(command: MemoryCommand, platform: &dyn Platform, output: &mut Output) -> Result<()> {
    match command {
        MemoryCommand::Regions { pid, filter } => {
            let memory = platform.attach(pid)?;
            let regions = memforge_app::regions(memory.as_ref(), &filter.into())?;
            if output.is_json() {
                return output.document("regions", json::regions(&regions));
            }
            region_table(&regions, output)
        }
        MemoryCommand::Read {
            pid,
            address,
            length,
        } => read(pid, address, length, platform, output),
    }
}

fn read(
    pid: ProcessId,
    address: MemoryAddress,
    length: u64,
    platform: &dyn Platform,
    output: &mut Output,
) -> Result<()> {
    if length > MAX_LENGTH {
        return Err(Error::InvalidInput(format!(
            "at most {MAX_LENGTH} bytes can be shown at once; use a snapshot for more"
        )));
    }
    // Fails if the range is empty or leaves the address space.
    AddressRange::new(address, length)?;
    let memory = platform.attach(pid)?;
    let bytes = read_bytes(memory.as_ref(), address, length as usize)?;
    if output.is_json() {
        // Parts that could not be read are left out.
        let mut parts: Vec<Value> = Vec::new();
        let mut start = 0;
        for part in bytes.chunk_by(|a, b| a.is_some() == b.is_some()) {
            let readable: Vec<u8> = part.iter().copied().flatten().collect();
            if !readable.is_empty() {
                let address = MemoryAddress::new(address.get() + start);
                parts
                    .push(json!({ "address": address.to_string(), "bytes": json::hex(&readable) }));
            }
            start += part.len() as u64;
        }
        return output.document("memory", parts.into());
    }
    for (index, line) in bytes.chunks(BYTES_PER_LINE).enumerate() {
        let start = address.get() + (index * BYTES_PER_LINE) as u64;
        output.line(hex_line(MemoryAddress::new(start), line))?;
    }
    Ok(())
}
