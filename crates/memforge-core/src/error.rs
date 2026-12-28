//! Error type shared by the engine and every platform backend.

use std::io;

use crate::address::AddressRange;
use crate::capability::Capability;
use crate::process::{ProcessId, ProcessIdentity};

pub type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The OS refused access. `hint` says what would be needed to be allowed.
    #[error("permission denied while trying to {operation}: {hint}")]
    PermissionDenied { operation: String, hint: String },

    #[error("there is no process with pid {0}")]
    ProcessNotFound(ProcessId),

    /// The process existed when it was attached but is gone now.
    #[error("process {0} has exited")]
    ProcessExited(ProcessId),

    #[error("{capability} is not supported on {platform}: {reason}")]
    Unsupported {
        capability: Capability,
        platform: String,
        reason: String,
    },

    #[error("memory at {0} cannot be read")]
    Unreadable(AddressRange),

    #[error("memory at {range} was not changed: {reason}")]
    Unwritable { range: AddressRange, reason: String },

    /// The first `written` bytes of the range hold new contents now.
    #[error("only the first {written} bytes at {range} were changed")]
    PartialWrite { range: AddressRange, written: usize },

    #[error("the protection of memory at {range} was not changed: {reason}")]
    ProtectionUnchanged { range: AddressRange, reason: String },

    #[error("invalid input: {0}")]
    InvalidInput(String),

    /// Going on would use more memory than the caller allowed.
    #[error("limit exceeded: {0}")]
    LimitExceeded(String),

    /// Earlier results were used with a process they do not belong to.
    #[error("the results belong to {expected}, which is not known to be the same as {actual}")]
    ProcessMismatch {
        expected: ProcessIdentity,
        actual: ProcessIdentity,
    },

    /// A file is damaged, or was not written by MemForge.
    #[error("the file cannot be used: {0}")]
    InvalidFile(String),

    /// The caller asked for the operation to stop.
    #[error("cancelled")]
    Cancelled,

    /// An OS call failed for a reason not covered by a more specific variant.
    #[error("could not {operation}: {source}")]
    Os {
        operation: String,
        source: io::Error,
    },
}

impl Error {
    /// An OS call failed with `source` while trying to `operation`.
    pub fn os(operation: impl Into<String>, source: io::Error) -> Self {
        Self::Os {
            operation: operation.into(),
            source,
        }
    }
}
