//! Linux backend, also used on Android.
//!
//! Processes and regions come from `/proc` and memory from `process_vm_readv`.
//! On other systems only the parsers are built, so their tests run everywhere.

#[cfg(any(target_os = "linux", target_os = "android"))]
mod memory;
#[cfg(any(target_os = "linux", target_os = "android", test))]
mod parse;
#[cfg(any(target_os = "linux", target_os = "android"))]
mod platform;

#[cfg(any(target_os = "linux", target_os = "android"))]
pub use platform::LinuxPlatform;
