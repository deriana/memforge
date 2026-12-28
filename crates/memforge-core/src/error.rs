//! Error type shared by the engine and every platform backend.

use std::io;

use crate::address::AddressRange;
use crate::capability::Capability;
use crate::process::ProcessId;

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

    #[error("invalid input: {0}")]
    InvalidInput(String),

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
