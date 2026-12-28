//! What the command line and the terminal interface have in common.

#![forbid(unsafe_code)]

mod snapshots;
mod text;
mod watch;

pub use snapshots::{
    SnapshotFile, default_snapshot_name, list_snapshots, save_snapshot, selected_bytes,
};
pub use text::{format_size, format_timestamp, parse_range, parse_size, printable};
pub use watch::{WatchEvent, Watcher};

use memforge_core::{MemoryRegion, ProcessMemory, RegionFilter, Result};

/// The regions of a process that match `filter`.
pub fn regions(memory: &dyn ProcessMemory, filter: &RegionFilter) -> Result<Vec<MemoryRegion>> {
    let mut regions = memory.regions()?;
    regions.retain(|region| filter.matches(region));
    Ok(regions)
}
