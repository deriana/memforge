//! Selects the backend for the operating system MemForge is built for.

#![forbid(unsafe_code)]

use memforge_core::Platform;

#[cfg(any(
    test,
    not(any(
        windows,
        target_os = "linux",
        target_os = "android",
        target_os = "macos"
    ))
))]
mod unsupported;

#[cfg(any(target_os = "linux", target_os = "android"))]
use memforge_platform_linux::LinuxPlatform as Native;
#[cfg(target_os = "macos")]
use memforge_platform_macos::MacPlatform as Native;
#[cfg(windows)]
use memforge_platform_windows::WindowsPlatform as Native;
#[cfg(not(any(
    windows,
    target_os = "linux",
    target_os = "android",
    target_os = "macos"
)))]
use unsupported::UnsupportedPlatform as Native;

/// The backend for this operating system. Where there is none, every
/// operation fails with an explicit capability error.
pub fn native() -> Box<dyn Platform> {
    Box::new(Native)
}
