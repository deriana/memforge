//! Changes the memory of a process, with checks before and after.
//!
//! This is the only place that calls [`WritableMemory::write`]. It never
//! changes the protection of memory: what the process itself could not write
//! is refused.

#![forbid(unsafe_code)]

use memforge_core::{
    AddressRange, CancellationToken, Error, IdentityMatch, MemoryAddress, MemoryRegion,
    MemoryState, Platform, ProcessIdentity, ProcessMemory, Result, WritableMemory,
};

/// Largest change that can be made at once. Typed values need a few bytes.
pub const MAX_BYTES: usize = 1 << 20;

#[derive(Debug, Clone, Default)]
pub struct WriteOptions {
    /// Also write to memory that is shared. Other processes see such a change,
    /// and it can end up in a file.
    pub allow_shared: bool,
    /// Write only if the memory holds these bytes at the moment.
    pub expected: Option<Vec<u8>>,
    /// Looked at right before the change, since the checks take some time.
    pub cancellation: CancellationToken,
}

/// What a completed change did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteReport {
    pub range: AddressRange,
    /// The bytes before the change, if they could be read.
    pub previous: Option<Vec<u8>>,
    pub verification: Verification,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verification {
    /// The memory held the new bytes right after the change.
    Confirmed,
    /// It held these instead. The process keeps running and may have replaced
    /// them already.
    Different(Vec<u8>),
    /// The memory can be written but not read.
    Unreadable,
}

/// Opens the process that `expected` describes for writing.
///
/// Fails if its pid belongs to another process by now, or if that cannot be
/// ruled out: a change to the wrong process cannot be taken back.
pub fn open(
    platform: &dyn Platform,
    expected: &ProcessIdentity,
) -> Result<Box<dyn WritableMemory>> {
    let memory = platform.attach_writable(expected.pid)?;
    let actual = memory.process().identity();
    if expected.compare(&actual) != IdentityMatch::Same {
        return Err(Error::ProcessMismatch {
            expected: expected.clone(),
            actual,
        });
    }
    Ok(memory)
}

/// Replaces the memory at `address` with `bytes`.
///
/// Nothing is written unless the whole range is writable at the moment. The
/// process can still change its layout during the write, which can then fail
/// halfway with [`Error::PartialWrite`].
pub fn write(
    memory: &dyn WritableMemory,
    address: MemoryAddress,
    bytes: &[u8],
    options: &WriteOptions,
) -> Result<WriteReport> {
    write_within(memory, &memory.regions()?, address, bytes, options)
}

/// Like [`write()`], with a list of regions that the caller obtained a moment
/// ago. This is for frequent writes, as listing the regions takes far longer
/// than writing a value.
pub fn write_within(
    memory: &dyn WritableMemory,
    regions: &[MemoryRegion],
    address: MemoryAddress,
    bytes: &[u8],
    options: &WriteOptions,
) -> Result<WriteReport> {
    if bytes.len() > MAX_BYTES {
        return Err(Error::LimitExceeded(format!(
            "at most {MAX_BYTES} bytes can be changed at once"
        )));
    }
    // Fails if the range is empty or leaves the address space.
    let range = AddressRange::new(address, bytes.len() as u64)?;
    check(regions, range, options.allow_shared)?;

    let previous = read_exactly(memory, range)?;
    if let Some(expected) = &options.expected
        && previous.as_ref() != Some(expected)
    {
        return Err(refused(range, "it does not hold the expected value"));
    }

    options.cancellation.check()?;
    let written = memory.write(address, bytes)?;
    // Addresses are fine to log, contents are not.
    tracing::info!(
        pid = memory.process().pid.get(),
        %address,
        written,
        "changed memory"
    );
    if written < bytes.len() {
        return Err(Error::PartialWrite { range, written });
    }

    // The change is done, so a failure to look at it is not a failed change.
    let verification = match read_exactly(memory, range) {
        Ok(Some(current)) if current == bytes => Verification::Confirmed,
        Ok(Some(current)) => Verification::Different(current),
        Ok(None) | Err(_) => Verification::Unreadable,
    };
    Ok(WriteReport {
        range,
        previous,
        verification,
    })
}

fn refused(range: AddressRange, reason: &str) -> Error {
    Error::Unwritable {
        range,
        reason: reason.into(),
    }
}

/// Checks that `range` is covered completely by regions that may be written.
///
/// See [`WriteOptions::allow_shared`] for the last parameter.
pub fn check(regions: &[MemoryRegion], range: AddressRange, allow_shared: bool) -> Result<()> {
    let mut next = range.start();
    while next < range.end() {
        let Some(region) = regions.iter().find(|region| region.range.contains(next)) else {
            return Err(refused(range, "a part of it is not mapped"));
        };
        if region.state != MemoryState::Committed || region.guarded || !region.permissions.write {
            return Err(refused(
                range,
                "its protection does not allow writing, and MemForge does not change that by itself",
            ));
        }
        if region.shared == Some(true) && !allow_shared {
            return Err(refused(
                range,
                "it is shared, so the change could reach other processes or a file; \
                 this has to be allowed explicitly",
            ));
        }
        next = region.range.end();
    }
    Ok(())
}

/// The bytes in `range`, or `None` if not all of them can be read.
fn read_exactly(memory: &dyn ProcessMemory, range: AddressRange) -> Result<Option<Vec<u8>>> {
    // At most `MAX_BYTES`, so the conversion cannot lose anything.
    let mut buffer = vec![0; range.size() as usize];
    match memory.read(range.start(), &mut buffer) {
        Ok(count) if count == buffer.len() => Ok(Some(buffer)),
        Ok(_) | Err(Error::Unreadable(_)) => Ok(None),
        Err(error) => Err(error),
    }
}
