//! Shows that the platform traits can be implemented and used as trait objects
//! without any operating system, and pins down the documented read semantics.

use memforge_core::{
    AddressRange, Capability, Error, MemoryAddress, MemoryPermissions, MemoryRegion, Platform,
    PlatformCapabilities, ProcessId, ProcessInfo, ProcessMemory, Result, Support,
};

const PID: ProcessId = ProcessId::new(7);
const BASE: MemoryAddress = MemoryAddress::new(0x1000);

struct InMemoryPlatform;

struct InMemoryProcess {
    info: ProcessInfo,
    data: Vec<u8>,
}

impl Platform for InMemoryPlatform {
    fn capabilities(&self) -> PlatformCapabilities {
        PlatformCapabilities::new("in-memory").with(
            Capability::MemoryReading,
            Support::Available {
                backend: "slice".into(),
            },
        )
    }

    fn processes(&self) -> Result<Vec<ProcessInfo>> {
        Ok(vec![ProcessInfo::new(PID, "fixture")])
    }

    fn process(&self, pid: ProcessId) -> Result<ProcessInfo> {
        self.processes()?
            .into_iter()
            .find(|process| process.pid == pid)
            .ok_or(Error::ProcessNotFound(pid))
    }

    fn attach(&self, pid: ProcessId) -> Result<Box<dyn ProcessMemory>> {
        Ok(Box::new(InMemoryProcess {
            info: self.process(pid)?,
            data: vec![1, 2, 3, 4],
        }))
    }
}

impl ProcessMemory for InMemoryProcess {
    fn process(&self) -> &ProcessInfo {
        &self.info
    }

    fn regions(&self) -> Result<Vec<MemoryRegion>> {
        let range = AddressRange::new(BASE, self.data.len() as u64)?;
        Ok(vec![MemoryRegion::new(range, MemoryPermissions::READ)])
    }

    fn read(&self, address: MemoryAddress, buffer: &mut [u8]) -> Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        let available = address
            .offset_from(BASE)
            .and_then(|offset| self.data.get(usize::try_from(offset).ok()?..))
            .filter(|available| !available.is_empty());
        let Some(available) = available else {
            return Err(Error::Unreadable(AddressRange::new(
                address,
                buffer.len() as u64,
            )?));
        };
        let count = available.len().min(buffer.len());
        buffer[..count].copy_from_slice(&available[..count]);
        Ok(count)
    }
}

#[test]
fn attached_process_can_be_shared_between_threads() {
    let platform: Box<dyn Platform> = Box::new(InMemoryPlatform);
    let memory = platform.attach(PID).unwrap();
    std::thread::scope(|scope| {
        for _ in 0..2 {
            scope.spawn(|| {
                let mut buffer = [0; 4];
                assert_eq!(memory.read(BASE, &mut buffer).unwrap(), 4);
                assert_eq!(buffer, [1, 2, 3, 4]);
            });
        }
    });
}

#[test]
fn reads_past_the_end_are_partial_and_then_fail() {
    let memory = InMemoryPlatform.attach(PID).unwrap();
    let mut buffer = [0; 4];
    let near_end = BASE.checked_add(3).unwrap();
    assert_eq!(memory.read(near_end, &mut buffer).unwrap(), 1);
    assert_eq!(buffer[0], 4);

    let end = memory.regions().unwrap()[0].range.end();
    assert!(matches!(
        memory.read(end, &mut buffer),
        Err(Error::Unreadable(range)) if range.start() == end
    ));
}

#[test]
fn unknown_processes_are_reported() {
    let missing = ProcessId::new(8);
    let error = InMemoryPlatform.attach(missing).err().unwrap();
    assert!(matches!(error, Error::ProcessNotFound(pid) if pid == missing));
    assert_eq!(error.to_string(), "there is no process with pid 8");
}

#[test]
fn undeclared_capabilities_stay_unsupported() {
    let capabilities = InMemoryPlatform.capabilities();
    assert!(capabilities.get(Capability::MemoryReading).is_usable());
    assert!(!capabilities.get(Capability::RegionInspection).is_usable());
}
