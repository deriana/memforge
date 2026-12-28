//! Results of scans on disk.

use std::io::BufReader;
use std::path::Path;

use memforge_core::{Error, Result};
use memforge_scanner::{ScanSession, read_results, write_results};
use memforge_snapshot::write_private_file;

use crate::pointers::file_name;

/// The name of the file for a program.
pub fn results_file_name(process: &str) -> String {
    format!("{}.results.txt", file_name(process))
}

pub fn save_results(path: &Path, session: &ScanSession, overwrite: bool) -> Result<()> {
    write_private_file(path, overwrite, |out| write_results(session, out))
}

/// Loads results. They may be from another process than the caller expects,
/// which [`ScanSession::check_process`] finds out.
pub fn load_results(path: &Path) -> Result<ScanSession> {
    let file = std::fs::File::open(path)
        .map_err(|error| Error::os(format!("read {}", path.display()), error))?;
    read_results(BufReader::new(file))
}
