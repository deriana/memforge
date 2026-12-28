//! An in-memory platform for tests.

#[path = "../../../memforge-scanner/tests/common/mod.rs"]
mod process;

use std::sync::{Arc, Mutex};

use memforge_core::{
    AddressRange, Error, MemoryAddress, MemoryPermissions, MemoryRegion, Platform,
    PlatformCapabilities, ProcessId, ProcessInfo, ProcessMemory, ProtectableMemory, Result,
    WritableMemory,
};
pub use process::FakeProcess;

/// Processes that the test can change while they are watched.
#[derive(Default)]
pub struct FakePlatform {
    processes: Mutex<Vec<(ProcessInfo, Option<Arc<FakeProcess>>)>>,
}

#[allow(dead_code)] // each test uses a part of it
impl FakePlatform {
    pub fn start(&self, pid: u32, start_time: u64, memory: Option<Arc<FakeProcess>>) {
        let info = ProcessInfo {
            start_time: Some(start_time),
            path: Some("/bin/app".into()),
            ..ProcessInfo::new(ProcessId::new(pid), "app")
        };
        self.processes.lock().unwrap().push((info, memory));
    }

    pub fn stop(&self, pid: u32) {
        self.processes
            .lock()
            .unwrap()
            .retain(|(info, _)| info.pid.get() != pid);
    }

    pub fn rename(&self, pid: u32, name: &str) {
        for (info, _) in self.processes.lock().unwrap().iter_mut() {
            if info.pid.get() == pid {
                info.name = name.into();
            }
        }
    }
}

struct Attached(Arc<FakeProcess>);

impl ProcessMemory for Attached {
    fn process(&self) -> &ProcessInfo {
        self.0.process()
    }

    fn regions(&self) -> Result<Vec<MemoryRegion>> {
        self.0.regions()
    }

    fn read(&self, address: MemoryAddress, buffer: &mut [u8]) -> Result<usize> {
        self.0.read(address, buffer)
    }
}

impl WritableMemory for Attached {
    fn write(&self, address: MemoryAddress, data: &[u8]) -> Result<usize> {
        match self.0.write_mapped(address.get(), data) {
            0 if !data.is_empty() => Err(Error::Unwritable {
                range: AddressRange::new(address, data.len() as u64)?,
                reason: "it is not mapped".into(),
            }),
            written => Ok(written),
        }
    }
}

impl ProtectableMemory for Attached {
    fn page_size(&self) -> u64 {
        0x1000
    }

    fn protect(&self, range: AddressRange, permissions: MemoryPermissions) -> Result<()> {
        self.0.protect(range, permissions)
    }
}

impl Platform for FakePlatform {
    fn capabilities(&self) -> PlatformCapabilities {
        PlatformCapabilities::new("fake")
    }

    fn processes(&self) -> Result<Vec<ProcessInfo>> {
        let processes = self.processes.lock().unwrap();
        Ok(processes.iter().map(|(info, _)| info.clone()).collect())
    }

    fn process(&self, pid: ProcessId) -> Result<ProcessInfo> {
        self.processes()?
            .into_iter()
            .find(|info| info.pid == pid)
            .ok_or(Error::ProcessNotFound(pid))
    }

    fn attach(&self, pid: ProcessId) -> Result<Box<dyn ProcessMemory>> {
        Ok(Box::new(self.find(pid)?))
    }

    fn attach_protectable(&self, pid: ProcessId) -> Result<Box<dyn ProtectableMemory>> {
        Ok(Box::new(self.find(pid)?))
    }

    fn attach_writable(&self, pid: ProcessId) -> Result<Box<dyn WritableMemory>> {
        Ok(Box::new(self.find(pid)?))
    }
}

impl FakePlatform {
    fn find(&self, pid: ProcessId) -> Result<Attached> {
        self.process(pid)?;
        let processes = self.processes.lock().unwrap();
        let memory = processes
            .iter()
            .find_map(|(info, memory)| (info.pid == pid).then(|| memory.clone()).flatten());
        match memory {
            Some(memory) => Ok(Attached(memory)),
            None => Err(Error::PermissionDenied {
                operation: "attach".into(),
                hint: "none".into(),
            }),
        }
    }
}
