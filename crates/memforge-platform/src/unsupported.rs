//! Stands in on operating systems without a backend.

use std::env::consts::OS;

use memforge_core::{
    Capability, Error, Platform, PlatformCapabilities, ProcessId, ProcessInfo, ProcessMemory,
    ProtectableMemory, Result, WritableMemory,
};

pub(crate) struct UnsupportedPlatform;

impl Platform for UnsupportedPlatform {
    fn capabilities(&self) -> PlatformCapabilities {
        PlatformCapabilities::new(OS)
    }

    fn processes(&self) -> Result<Vec<ProcessInfo>> {
        Err(unsupported(Capability::ProcessEnumeration))
    }

    fn process(&self, _pid: ProcessId) -> Result<ProcessInfo> {
        Err(unsupported(Capability::ProcessEnumeration))
    }

    fn attach(&self, _pid: ProcessId) -> Result<Box<dyn ProcessMemory>> {
        Err(unsupported(Capability::MemoryReading))
    }

    fn attach_writable(&self, _pid: ProcessId) -> Result<Box<dyn WritableMemory>> {
        Err(unsupported(Capability::MemoryWriting))
    }

    fn attach_protectable(&self, _pid: ProcessId) -> Result<Box<dyn ProtectableMemory>> {
        Err(unsupported(Capability::ProtectionChange))
    }
}

fn unsupported(capability: Capability) -> Error {
    Error::Unsupported {
        capability,
        platform: OS.into(),
        reason: "MemForge has no backend for this operating system".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_operation_names_the_missing_capability() {
        let platform = UnsupportedPlatform;
        for capability in Capability::ALL {
            assert!(!platform.capabilities().get(capability).is_usable());
        }
        assert!(matches!(
            platform.processes(),
            Err(Error::Unsupported {
                capability: Capability::ProcessEnumeration,
                ..
            })
        ));
        assert!(matches!(
            platform.attach(ProcessId::new(1)),
            Err(Error::Unsupported {
                capability: Capability::MemoryReading,
                ..
            })
        ));
    }
}
