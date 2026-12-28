use memforge_app::{hex_line, read_bytes};
use memforge_core::{AddressRange, Error, MemoryAddress, Platform, ProcessId, Result, Value};
use memforge_memory::{Verification, WriteOptions, write};
use serde_json::json;

use super::{confirm, optional, region_table};
use crate::args::{MemoryCommand, WriteArguments};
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
        MemoryCommand::Write(arguments) => change(&arguments, platform, output),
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
        let mut parts: Vec<serde_json::Value> = Vec::new();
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

fn change(arguments: &WriteArguments, platform: &dyn Platform, output: &mut Output) -> Result<()> {
    let WriteArguments {
        pid,
        address,
        data_type,
        ..
    } = *arguments;
    let value = Value::parse(data_type, &arguments.value)?;
    let bytes = value.to_bytes();
    let expected = arguments
        .expect
        .as_deref()
        .map(|text| Value::parse(data_type, text))
        .transpose()?;
    let options = WriteOptions {
        allow_shared: arguments.allow_shared,
        expected: expected.as_ref().map(Value::to_bytes),
    };

    let memory = platform.attach_writable(pid)?;
    if !arguments.yes {
        let mut current = vec![0; bytes.len()];
        let current = match memory.read(address, &mut current) {
            Ok(count) => Value::decode(data_type, &current[..count]),
            Err(Error::Unreadable(_)) => None,
            Err(error) => return Err(error),
        };
        confirm(&format!(
            "This changes the {data_type} at {address} in {} from {} to {value}.\n\
             A wrong change can crash the process or damage its data.",
            memory.process().identity(),
            optional(current)
        ))?;
    }

    let report = write(memory.as_ref(), address, &bytes, &options)?;
    let decode = |bytes: &[u8]| Value::decode(data_type, bytes).map(|value| value.to_string());
    let previous = report.previous.as_deref().and_then(decode);
    let current = match &report.verification {
        Verification::Confirmed => Some(value.to_string()),
        Verification::Different(bytes) => decode(bytes),
        Verification::Unreadable => None,
    };
    if output.is_json() {
        let data = json!({
            "address": address.to_string(),
            "type": data_type.name(),
            "value": value.to_string(),
            "previous": previous,
            "current": current,
            "verified": report.verification == Verification::Confirmed,
        });
        return output.document("written", data);
    }
    output.line(format_args!(
        "changed {address} from {} to {value}",
        optional(previous)
    ))?;
    match report.verification {
        Verification::Confirmed => Ok(()),
        Verification::Different(_) => output.line(format_args!(
            "It already holds {} again, so the process seems to replace it.",
            optional(current)
        )),
        Verification::Unreadable => output.line("The result could not be read back."),
    }
}
