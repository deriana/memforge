//! Platform-agnostic domain model of MemForge.
//!
//! This crate knows nothing about any operating system. It defines processes,
//! addresses, regions and capabilities, and the traits a backend implements.

#![forbid(unsafe_code)]

mod address;
pub mod backend;
mod capability;
mod error;
mod platform;
mod process;
mod region;

pub use address::{AddressRange, MemoryAddress, PointerWidth};
pub use capability::{Capability, PlatformCapabilities, Support};
pub use error::{Error, Result};
pub use platform::{Platform, ProcessMemory};
pub use process::{
    IdentityMatch, ProcessArchitecture, ProcessFilter, ProcessId, ProcessIdentity, ProcessInfo,
};
pub use region::{MemoryPermissions, MemoryRegion, MemoryState, MemoryType, RegionFilter};
