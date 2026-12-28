//! Windows backend.
//!
//! Processes come from the Tool Help API, regions from `VirtualQueryEx` and
//! memory from `ReadProcessMemory` and `WriteProcessMemory`. `VirtualProtectEx`
//! changes protections. The crate is empty on other systems.

#![cfg(windows)]

mod memory;
mod process;

use memforge_core::{
    Capability, Error, Platform, PlatformCapabilities, ProcessId, ProcessInfo, ProcessMemory,
    ProtectableMemory, Result, Support, WritableMemory,
};

use crate::memory::{Access, WindowsProcess};
use crate::process::Details;

#[derive(Debug, Clone, Copy, Default)]
pub struct WindowsPlatform;

impl Platform for WindowsPlatform {
    fn capabilities(&self) -> PlatformCapabilities {
        let restricted = |backend: &str| Support::Restricted {
            backend: backend.into(),
            condition: "processes of other users usually need an elevated MemForge, \
                        and protected processes stay inaccessible"
                .into(),
        };
        PlatformCapabilities::new("Windows")
            .with(
                Capability::ProcessEnumeration,
                Support::Available {
                    backend: "Tool Help".into(),
                },
            )
            .with(Capability::RegionInspection, restricted("VirtualQueryEx"))
            .with(
                Capability::PermissionInspection,
                restricted("VirtualQueryEx"),
            )
            .with(Capability::MemoryReading, restricted("ReadProcessMemory"))
            .with(Capability::MemoryWriting, restricted("WriteProcessMemory"))
            .with(Capability::ProtectionChange, restricted("VirtualProtectEx"))
    }

    fn processes(&self) -> Result<Vec<ProcessInfo>> {
        let mut details = Details::default();
        Ok(process::entries()?
            .into_iter()
            .map(|entry| details.complete(entry))
            .collect())
    }

    fn process(&self, pid: ProcessId) -> Result<ProcessInfo> {
        process::entry(pid)?
            .map(|entry| Details::default().complete(entry))
            .ok_or(Error::ProcessNotFound(pid))
    }

    fn attach(&self, pid: ProcessId) -> Result<Box<dyn ProcessMemory>> {
        Ok(Box::new(WindowsProcess::open(pid, Access::Read)?))
    }

    fn attach_writable(&self, pid: ProcessId) -> Result<Box<dyn WritableMemory>> {
        Ok(Box::new(WindowsProcess::open(pid, Access::Write)?))
    }

    fn attach_protectable(&self, pid: ProcessId) -> Result<Box<dyn ProtectableMemory>> {
        Ok(Box::new(WindowsProcess::open(pid, Access::Protect)?))
    }
}
