//! Snapshot files on disk.

use std::path::{Path, PathBuf};

use memforge_core::{Control, Error, MemoryRegion, ProcessId, ProcessMemory, Result};
use memforge_snapshot::{
    CaptureOptions, CaptureSummary, SnapshotMetadata, capture, open_snapshot, write_private_file,
};

/// File name extension of snapshots.
const EXTENSION: &str = "mfsnap";

/// A name for a new snapshot, made of the pid and the time.
pub fn default_snapshot_name(pid: ProcessId, timestamp: u64) -> String {
    format!("memforge-{pid}-{timestamp}.{EXTENSION}")
}

/// Memory that a snapshot of `regions` would copy.
pub fn selected_bytes(regions: &[MemoryRegion]) -> u64 {
    regions
        .iter()
        .filter(|region| region.is_readable())
        .fold(0, |sum, region| sum.saturating_add(region.range.size()))
}

/// Captures `regions` into a new file.
pub fn save_snapshot(
    memory: &dyn ProcessMemory,
    regions: &[MemoryRegion],
    options: &CaptureOptions,
    path: &Path,
    overwrite: bool,
    control: &mut Control,
) -> Result<CaptureSummary> {
    write_private_file(path, overwrite, |out| {
        capture(memory, regions, options, out, control)
    })
}

/// A file that has the name of a snapshot.
#[derive(Debug)]
pub struct SnapshotFile {
    pub path: PathBuf,
    pub size: u64,
    /// The metadata, or why it cannot be read. The integrity was not checked.
    pub metadata: Result<SnapshotMetadata>,
}

/// The snapshots in `folder`, latest first and unreadable ones at the end.
pub fn list_snapshots(folder: &Path) -> Result<Vec<SnapshotFile>> {
    let failed = |error| Error::os(format!("list {}", folder.display()), error);
    let mut files = Vec::new();
    for entry in std::fs::read_dir(folder).map_err(failed)? {
        let path = entry.map_err(failed)?.path();
        if path
            .extension()
            .is_none_or(|extension| extension != EXTENSION)
        {
            continue;
        }
        // The file may have been deleted meanwhile.
        let Ok(details) = path.metadata() else {
            continue;
        };
        if details.is_file() {
            files.push(SnapshotFile {
                size: details.len(),
                metadata: open_snapshot(&path).map(|reader| reader.metadata().clone()),
                path,
            });
        }
    }
    files.sort_by(|a, b| {
        let time = |file: &SnapshotFile| file.metadata.as_ref().ok().map(|data| data.timestamp);
        time(b).cmp(&time(a)).then_with(|| a.path.cmp(&b.path))
    });
    Ok(files)
}
