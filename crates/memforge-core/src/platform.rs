//! The contract between the engine and an operating system backend.
//!
//! Attaching yields a handle that owns whatever the OS needs to keep access,
//! such as a process handle on Windows or a task port on macOS. See
//! `docs/adr/0002-handle-based-backend.md` for why it is not a set of calls
//! that each take a pid.

use crate::address::{AddressRange, MemoryAddress};
use crate::capability::{Capability, PlatformCapabilities};
use crate::error::{Error, Result};
use crate::process::{ProcessId, ProcessInfo};
use crate::region::{MemoryPermissions, MemoryRegion};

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

    /// Opens a process for reading and writing.
    ///
    /// This is separate from [`attach`](Self::attach), so that everything that
    /// only reads does not even ask the OS for the right to write.
    fn attach_writable(&self, _pid: ProcessId) -> Result<Box<dyn WritableMemory>> {
        Err(Error::Unsupported {
            capability: Capability::MemoryWriting,
            platform: self.capabilities().platform().into(),
            reason: "not implemented by this backend".into(),
        })
    }

    /// Opens a process for reading and for changing the protection of its
    /// memory. The right to do so is not requested for anything else.
    fn attach_protectable(&self, _pid: ProcessId) -> Result<Box<dyn ProtectableMemory>> {
        Err(Error::Unsupported {
            capability: Capability::ProtectionChange,
            platform: self.capabilities().platform().into(),
            reason: "not implemented by this backend".into(),
        })
    }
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

/// Access to the memory of one process that includes changing it.
///
/// Use `memforge-memory` instead of calling [`write`](Self::write) directly. It
/// checks the target first and the result afterwards.
pub trait WritableMemory: ProcessMemory {
    /// Replaces memory with `data` and returns how many leading bytes were
    /// written.
    ///
    /// Only memory that the process itself may write is changed. A backend must
    /// not change the protection to get further, and has to prevent the OS from
    /// doing so on its behalf. If not even the first byte could be written the
    /// result is [`Error::Unwritable`], so a count of zero is only returned for
    /// empty data.
    fn write(&self, address: MemoryAddress, data: &[u8]) -> Result<usize>;
}

/// Access to the memory of one process that includes changing its protection.
///
/// Use `memforge-protection` instead of calling [`protect`](Self::protect)
/// directly. It decides what is acceptable and restores changes.
pub trait ProtectableMemory: ProcessMemory {
    /// The smallest unit that can be protected, a power of two.
    fn page_size(&self) -> u64;

    /// Sets the protection of `range`, which must consist of whole pages of one
    /// region. Attributes that the permissions do not cover, such as
    /// copy-on-write and caching, are kept.
    ///
    /// Fails with [`Error::ProtectionUnchanged`] if the OS refuses.
    fn protect(&self, range: AddressRange, permissions: MemoryPermissions) -> Result<()>;
}
