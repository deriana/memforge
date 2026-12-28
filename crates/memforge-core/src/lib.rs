//! Platform-agnostic domain model of MemForge.
//!
//! This crate knows nothing about any operating system. It defines processes,
//! addresses, regions and capabilities, and the traits a backend implements.

#![forbid(unsafe_code)]

mod address;
pub mod backend;
mod capability;
mod control;
mod error;
mod platform;
mod process;
pub mod reading;
mod region;
mod value;

pub use address::{AddressRange, MemoryAddress, PointerWidth};
pub use capability::{Capability, PlatformCapabilities, Support};
pub use control::{CancellationToken, Control, Progress};
pub use error::{Error, Result};
pub use platform::{Platform, ProcessMemory, ProtectableMemory, WritableMemory};
pub use process::{
    IdentityMatch, ProcessArchitecture, ProcessFilter, ProcessId, ProcessIdentity, ProcessInfo,
};
pub use region::{
    MemoryPermissions, MemoryRegion, MemoryState, MemoryType, RegionChanges, RegionFilter,
};
pub use value::{MemoryDataType, TypeName, Value};
