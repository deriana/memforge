//! macOS backend.
//!
//! Processes come from `libproc`, regions and memory from the Mach VM calls.
//! Those need the target's task port, which macOS only hands to root or to
//! programs with a debugger entitlement. The crate is empty on other systems.

#![cfg(target_os = "macos")]

mod memory;
mod process;

use memforge_core::{
    Capability, Platform, PlatformCapabilities, ProcessId, ProcessInfo, ProcessMemory,
    ProtectableMemory, Result, Support, WritableMemory,
};

use crate::memory::MacProcess;

#[derive(Debug, Clone, Copy, Default)]
pub struct MacPlatform;

impl Platform for MacPlatform {
    fn capabilities(&self) -> PlatformCapabilities {
        let restricted = |backend: &str| Support::Restricted {
            backend: backend.into(),
            condition: "needs root or a debugger entitlement; System Integrity Protection \
                        and the hardened runtime block many processes regardless"
                .into(),
        };
        PlatformCapabilities::new("macOS")
            .with(
                Capability::ProcessEnumeration,
                Support::Available {
                    backend: "libproc".into(),
                },
            )
            .with(Capability::RegionInspection, restricted("mach_vm_region"))
            .with(
                Capability::PermissionInspection,
                restricted("mach_vm_region"),
            )
            .with(
                Capability::MemoryReading,
                restricted("mach_vm_read_overwrite"),
            )
            .with(Capability::MemoryWriting, restricted("mach_vm_write"))
            .with(Capability::ProtectionChange, restricted("mach_vm_protect"))
    }

    fn processes(&self) -> Result<Vec<ProcessInfo>> {
        Ok(process::pids()?
            .into_iter()
            .filter_map(process::info)
            .collect())
    }

    fn process(&self, pid: ProcessId) -> Result<ProcessInfo> {
        process::find(pid)
    }

    fn attach(&self, pid: ProcessId) -> Result<Box<dyn ProcessMemory>> {
        Ok(Box::new(MacProcess::open(pid)?))
    }

    fn attach_writable(&self, pid: ProcessId) -> Result<Box<dyn WritableMemory>> {
        // A task port always allows both.
        Ok(Box::new(MacProcess::open(pid)?))
    }

    fn attach_protectable(&self, pid: ProcessId) -> Result<Box<dyn ProtectableMemory>> {
        Ok(Box::new(MacProcess::open(pid)?))
    }
}
