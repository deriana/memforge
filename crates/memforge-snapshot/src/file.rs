//! Files with sensitive contents.

use std::fs::File;
use std::io::{BufReader, BufWriter, ErrorKind, Write};
use std::path::Path;

use memforge_core::{Error, Result};

use crate::reader::SnapshotReader;

pub fn open_snapshot(path: &Path) -> Result<SnapshotReader<BufReader<File>>> {
    let file =
        File::open(path).map_err(|error| Error::os(format!("open {}", path.display()), error))?;
    SnapshotReader::new(BufReader::with_capacity(1 << 16, file))
}

/// Creates a file with what `write` produces.
///
/// The contents go to a temporary file next to it, which only takes its place
/// once `write` succeeded. After an error nothing is left behind. On Unix only
/// the current user gets access. On Windows the folder decides.
pub fn write_private_file<T>(
    path: &Path,
    overwrite: bool,
    write: impl FnOnce(&mut dyn Write) -> Result<T>,
) -> Result<T> {
    let failed = |error| Error::os(format!("create {}", path.display()), error);
    let exists = || failed(std::io::Error::from(ErrorKind::AlreadyExists));
    // Checked again at the end, but the user should not wait for nothing.
    if !overwrite && path.try_exists().map_err(failed)? {
        return Err(exists());
    }
    let folder = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut temporary = tempfile::Builder::new()
        .prefix(".memforge-")
        .suffix(".tmp")
        .tempfile_in(folder)
        .map_err(failed)?;
    let mut out = BufWriter::with_capacity(1 << 16, temporary.as_file_mut());
    let result = write(&mut out)?;
    out.flush().map_err(failed)?;
    drop(out);
    temporary.as_file().sync_all().map_err(failed)?;
    let persisted = if overwrite {
        temporary.persist(path)
    } else {
        temporary.persist_noclobber(path)
    };
    persisted.map_err(|error| failed(error.error))?;
    Ok(result)
}
