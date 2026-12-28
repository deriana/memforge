use std::ops::Range;

use memforge_core::reading::read_with_holes;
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
    let range = AddressRange::new(address, length)?;
    let memory = platform.attach(pid)?;
    let mut buffer = vec![0; length as usize];
    let mut readable = Vec::new();
    read_with_holes(memory.as_ref(), address, &mut buffer, &mut readable)?;
    if readable.is_empty() {
        return Err(Error::Unreadable(range));
    }
    if output.is_json() {
        let parts: Vec<Value> = readable
            .iter()
            .map(|part| {
                let address = MemoryAddress::new(address.get() + part.start as u64);
                json!({ "address": address.to_string(), "bytes": json::hex(&buffer[part.clone()]) })
            })
            .collect();
        return output.document("memory", parts.into());
    }
    for start in (0..buffer.len()).step_by(BYTES_PER_LINE) {
        let end = buffer.len().min(start + BYTES_PER_LINE);
        let address = MemoryAddress::new(address.get() + start as u64);
        output.line(hex_line(address, &buffer, start..end, &readable))?;
    }
    Ok(())
}

fn hex_line(
    address: MemoryAddress,
    buffer: &[u8],
    line: Range<usize>,
    readable: &[Range<usize>],
) -> String {
    let (mut numbers, mut text) = (String::new(), String::new());
    for index in line {
        if readable.iter().any(|part| part.contains(&index)) {
            let byte = buffer[index];
            numbers += &format!("{byte:02x} ");
            let visible = byte.is_ascii_graphic() || byte == b' ';
            text.push(if visible { byte.into() } else { '.' });
        } else {
            numbers += "?? ";
            text.push('?');
        }
    }
    format!("{address}  {numbers:<48} {text}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unreadable_bytes_are_marked() {
        let line = hex_line(
            MemoryAddress::new(0x10),
            b"A\0\x7f",
            0..3,
            std::slice::from_ref(&(0..2)),
        );
        assert_eq!(line, format!("0x000000000010  {:<48} A.?", "41 00 ?? "));
    }
}
