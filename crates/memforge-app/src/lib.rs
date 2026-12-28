//! What the command line and the terminal interface have in common.

#![forbid(unsafe_code)]

mod pointers;
mod results;
mod saved;
mod snapshots;
mod text;
mod watch;

pub use pointers::{
    load_paths, load_snapshot, locate, open_process, parse_location, paths_file_name, save_paths,
};
pub use results::{load_results, results_file_name, save_results};
pub use saved::{Place, SavedValue, find_paths, load_values, save_values, values_file_name};
pub use snapshots::{
    SnapshotFile, default_snapshot_name, list_snapshots, save_snapshot, selected_bytes,
};
pub use text::{
    format_protection, format_size, format_timestamp, hex_line, parse_range, parse_size, printable,
};
pub use watch::{WatchEvent, Watcher};

use memforge_core::reading::read_with_holes;
use memforge_core::{
    AddressRange, Error, MemoryAddress, MemoryRegion, ProcessMemory, RegionFilter, Result,
};

/// The regions of a process that match `filter`.
pub fn regions(memory: &dyn ProcessMemory, filter: &RegionFilter) -> Result<Vec<MemoryRegion>> {
    let mut regions = memory.regions()?;
    regions.retain(|region| filter.matches(region));
    Ok(regions)
}

/// Reads `len` bytes, with `None` for the ones that cannot be read. At the end
/// of the address space there are fewer.
pub fn read_bytes(
    memory: &dyn ProcessMemory,
    address: MemoryAddress,
    len: usize,
) -> Result<Vec<Option<u8>>> {
    let left = usize::try_from(u64::MAX - address.get()).unwrap_or(usize::MAX);
    let mut buffer = vec![0; len.min(left)];
    let mut readable = Vec::new();
    read_with_holes(memory, address, &mut buffer, &mut readable)?;
    if readable.is_empty() {
        return Err(Error::Unreadable(AddressRange::new(address, len as u64)?));
    }
    let mut bytes = vec![None; buffer.len()];
    for part in readable {
        for index in part {
            bytes[index] = Some(buffer[index]);
        }
    }
    Ok(bytes)
}
