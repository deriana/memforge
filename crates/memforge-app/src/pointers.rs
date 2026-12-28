//! Lists of pointer paths on disk, and where paths are followed.

use std::io::Read;
use std::path::Path;

use memforge_core::{Control, Error, MemoryAddress, Platform, ProcessId, ProcessMemory, Result};
use memforge_pointer::{Base, Layout, PointerPath, read_paths, write_paths};
use memforge_snapshot::{SnapshotMemory, open_snapshot, write_private_file};

/// Largest list of paths that is read.
const MAX_LIST: u64 = 64 << 20;

/// Largest snapshot that is loaded into memory.
const MAX_SNAPSHOT: u64 = 4 << 30;

/// Opens a running process for following pointers.
pub fn open_process(
    platform: &dyn Platform,
    pid: ProcessId,
) -> Result<(Box<dyn ProcessMemory>, Layout)> {
    let memory = platform.attach(pid)?;
    let layout = Layout::new(memory.as_ref())?;
    Ok((memory, layout))
}

/// Loads a snapshot for following pointers.
pub fn load_snapshot(
    path: &Path,
    control: &mut Control,
) -> Result<(Box<dyn ProcessMemory>, Layout)> {
    let memory = SnapshotMemory::load(open_snapshot(path)?, MAX_SNAPSHOT, control)?;
    let layout = Layout::of_part(&memory)?;
    Ok((Box::new(memory), layout))
}

/// Parses an address, or a pointer path such as `game.exe+0x1a40,0x10`.
pub fn parse_location(text: &str) -> Result<PointerPath> {
    let text = text.trim();
    if text.contains(['+', ',']) {
        return text.parse();
    }
    Ok(PointerPath {
        base: Base::Address(text.parse()?),
        offsets: Vec::new(),
    })
}

/// The address that a location stands for at the moment.
pub fn locate(memory: &dyn ProcessMemory, location: &PointerPath) -> Result<MemoryAddress> {
    // Whether the memory at an address is usable is not decided here.
    if let (Base::Address(address), []) = (&location.base, location.offsets.as_slice()) {
        return Ok(*address);
    }
    let resolution = Layout::new(memory)?.resolve(memory, location)?;
    resolution.target().ok_or_else(|| {
        let reason = resolution.broken.map(|broken| broken.to_string());
        Error::InvalidInput(format!(
            "{location} leads nowhere: {}",
            reason.unwrap_or_default()
        ))
    })
}

/// The name of the list for a program, so that the next run finds it.
pub fn paths_file_name(process: &str) -> String {
    format!("{}.pointers.txt", file_name(process))
}

/// The name of a process without anything that has a meaning in paths.
pub(crate) fn file_name(process: &str) -> String {
    process
        .chars()
        .map(|letter| match letter {
            letter if letter.is_alphanumeric() || " ._-".contains(letter) => letter,
            _ => '_',
        })
        .collect()
}

pub fn save_paths(path: &Path, paths: &[PointerPath], overwrite: bool) -> Result<()> {
    write_private_file(path, overwrite, |out| {
        out.write_all(write_paths(paths).as_bytes())
            .map_err(|error| Error::os("write the pointer paths", error))
    })
}

pub fn load_paths(path: &Path) -> Result<Vec<PointerPath>> {
    read_paths(&read_list(path)?)
}

/// The text of a list of paths.
pub(crate) fn read_list(path: &Path) -> Result<String> {
    let failed = |error| Error::os(format!("read {}", path.display()), error);
    let file = std::fs::File::open(path).map_err(failed)?;
    let mut bytes = Vec::new();
    file.take(MAX_LIST + 1)
        .read_to_end(&mut bytes)
        .map_err(failed)?;
    if bytes.len() as u64 > MAX_LIST {
        return Err(Error::InvalidFile("the list of paths is too long".into()));
    }
    String::from_utf8(bytes)
        .map_err(|_| Error::InvalidFile("it is not a list of pointer paths".into()))
}
