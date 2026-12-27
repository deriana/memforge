//! The contract between the engine and an operating system backend.
//!
//! Attaching yields a handle that owns whatever the OS needs to keep access,
//! such as a process handle on Windows or a task port on macOS. See
//! `docs/adr/0002-handle-based-backend.md` for why it is not a set of calls
//! that each take a pid.

use crate::address::MemoryAddress;
use crate::capability::PlatformCapabilities;
use crate::error::Result;
use crate::process::{ProcessId, ProcessInfo};
use crate::region::MemoryRegion;

/// An operating system backend.
pub trait Platform: Send + Sync {
    fn capabilities(&self) -> PlatformCapabilities;

    /// Lists running processes.
    ///
    /// Details the caller may not see are left empty instead of failing the
    /// listing, and processes that exit meanwhile are skipped.
    fn processes(&self) -> Result<Vec<ProcessInfo>>;

    fn process(&self, pid: ProcessId) -> Result<ProcessInfo>;

    /// Opens a process for reading. Dropping the handle detaches from it.
    ///
    /// Fails with [`Error::PermissionDenied`](crate::Error::PermissionDenied)
    /// if the OS refuses. Backends never try to raise their own privileges.
    fn attach(&self, pid: ProcessId) -> Result<Box<dyn ProcessMemory>>;
}

/// Read-only access to the memory of one process.
///
/// The target keeps running, so two calls may see different contents or a
/// different layout.
pub trait ProcessMemory: Send + Sync {
    /// The process as it was when it was attached.
    fn process(&self) -> &ProcessInfo;

    /// Lists mapped regions in ascending address order without overlaps.
    fn regions(&self) -> Result<Vec<MemoryRegion>>;

    /// Reads into `buffer` and returns how many leading bytes were filled.
    ///
    /// A count below `buffer.len()` means the memory after it could not be
    /// read. If not even the first byte could be read the result is an error,
    /// so a count of zero is only returned for an empty buffer. Bytes past the
    /// count are unspecified.
    fn read(&self, address: MemoryAddress, buffer: &mut [u8]) -> Result<usize>;
}
