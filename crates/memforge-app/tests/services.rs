//! Tests the services on an in-memory platform.

#[path = "../../memforge-scanner/tests/common/mod.rs"]
mod common;

use std::sync::{Arc, Mutex};

use common::FakeProcess;
use memforge_app::{WatchEvent, Watcher, list_snapshots, save_snapshot};
use memforge_core::{
    Control, Error, MemoryAddress, MemoryRegion, Platform, PlatformCapabilities, ProcessId,
    ProcessInfo, ProcessMemory, Result,
};
use memforge_snapshot::CaptureOptions;

/// Processes that the test can change while they are watched.
#[derive(Default)]
struct FakePlatform {
    processes: Mutex<Vec<(ProcessInfo, Option<Arc<FakeProcess>>)>>,
}

impl FakePlatform {
    fn start(&self, pid: u32, start_time: u64, memory: Option<Arc<FakeProcess>>) {
        let info = ProcessInfo {
            start_time: Some(start_time),
            path: Some("/bin/app".into()),
            ..ProcessInfo::new(ProcessId::new(pid), "app")
        };
        self.processes.lock().unwrap().push((info, memory));
    }

    fn stop(&self, pid: u32) {
        self.processes
            .lock()
            .unwrap()
            .retain(|(info, _)| info.pid.get() != pid);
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
        self.process(pid)?;
        let processes = self.processes.lock().unwrap();
        let memory = processes
            .iter()
            .find_map(|(info, memory)| (info.pid == pid).then(|| memory.clone()).flatten());
        match memory {
            Some(memory) => Ok(Box::new(Attached(memory))),
            None => Err(Error::PermissionDenied {
                operation: "attach".into(),
                hint: "none".into(),
            }),
        }
    }
}

#[test]
fn a_restart_is_told_apart_from_other_instances() {
    let platform = FakePlatform::default();
    platform.start(1, 10, None);
    platform.start(2, 11, None);
    let mut watcher = Watcher::new(&platform, ProcessId::new(1)).unwrap();
    assert!(watcher.access_error().is_some());
    assert_eq!(watcher.poll(&platform).unwrap(), []);

    platform.stop(1);
    assert_eq!(watcher.poll(&platform).unwrap(), [WatchEvent::Exited]);
    // The other instance was already there.
    assert_eq!(watcher.poll(&platform).unwrap(), []);
    platform.start(3, 20, None);
    let events = watcher.poll(&platform).unwrap();
    assert!(matches!(&events[..], [WatchEvent::Restarted(info)] if info.pid.get() == 3));
    assert!(watcher.is_running());
}

#[test]
fn a_reused_pid_counts_as_an_exit_and_a_restart() {
    let platform = FakePlatform::default();
    platform.start(1, 10, None);
    let mut watcher = Watcher::new(&platform, ProcessId::new(1)).unwrap();
    platform.stop(1);
    platform.start(1, 20, None);
    assert_eq!(watcher.poll(&platform).unwrap(), [WatchEvent::Exited]);
    let events = watcher.poll(&platform).unwrap();
    assert!(matches!(&events[..], [WatchEvent::Restarted(_)]));
}

#[test]
fn changes_of_the_layout_and_the_name_are_reported() {
    let platform = FakePlatform::default();
    let memory = Arc::new(
        FakeProcess::new()
            .map(0x1000, vec![0; 0x1000])
            .map(0x5000, vec![0; 0x1000]),
    );
    platform.start(1, 10, Some(memory.clone()));
    let mut watcher = Watcher::new(&platform, ProcessId::new(1)).unwrap();
    memory.unmap(0x5000);
    platform.processes.lock().unwrap()[0].0.name = "renamed".into();
    let events = watcher.poll(&platform).unwrap();
    let [
        WatchEvent::RegionsChanged(changes),
        WatchEvent::MetadataChanged { before, after },
    ] = &events[..]
    else {
        panic!("{events:?}");
    };
    assert_eq!(changes.removed.len(), 1);
    assert_eq!(
        (before.name.as_str(), after.name.as_str()),
        ("app", "renamed")
    );
    assert_eq!(watcher.poll(&platform).unwrap(), []);
}

#[test]
fn snapshots_are_listed_with_their_state() {
    let folder = tempfile::tempdir().unwrap();
    let memory = FakeProcess::new().map(0x1000, vec![0; 0x1000]);
    save_snapshot(
        &memory,
        &memory.regions().unwrap(),
        &CaptureOptions::default(),
        &folder.path().join("good.mfsnap"),
        false,
        &mut Control::default(),
    )
    .unwrap();
    std::fs::write(folder.path().join("bad.mfsnap"), "text").unwrap();
    std::fs::write(folder.path().join("other.txt"), "text").unwrap();
    let files = list_snapshots(folder.path()).unwrap();
    assert_eq!(files.len(), 2);
    assert_eq!(files[0].metadata.as_ref().unwrap().process.name, "fake");
    assert!(files[1].metadata.is_err());
}
