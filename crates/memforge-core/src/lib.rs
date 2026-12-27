//! Platform-agnostic domain model of MemForge.
//!
//! This crate knows nothing about any operating system. It defines processes,
//! addresses, regions and capabilities, and the traits a backend implements.

#![forbid(unsafe_code)]

mod capability;

pub use capability::{Capability, PlatformCapabilities, Support};
